# Team seat service-availability gate (FR-14 / AC-25)

## Scope

- Membership owns seat occupancy and calls a typed account-owned availability
  port before creating a new occupied seat. Membership never reads `acct_*`
  tables and never recomputes Credits.
- Account owns the availability decision: `acct_billing_policy` organization
  resolution plus the live Token Bank lot subledger.
- No CloudRouter or enterprise-admin source is changed here.

## Account contract

`sdkwork-account-service` now exposes:

- `TeamServiceAvailabilityQuery { tenant_id, organization_id }`
- `TeamServiceAvailability::{CreditsAvailable { usable_points }, ByokExempt, NoUsableCredits }`
- `TeamServiceAvailabilityPort::team_service_availability(query)`

`PostgresBillingPolicyStore::team_service_availability` implements it:

1. resolve the **organization-level** billing policy (`owner_user_id = "0"`,
   no API key) with the existing scope precedence;
2. an explicit `ChargeMode::Byok` returns `ByokExempt`;
3. otherwise sum live, unexpired, unreserved Token Bank
   `remaining_amount` values for the organization wallet. A wallet with no
   lot rows keeps the existing account-admission legacy aggregate fallback;
4. positive usable points return `CreditsAvailable`, everything else returns
   `NoUsableCredits`.

Credit line, postpaid invoice, plan allowance and free trial do not make a
team organization service-available on their own. This mirrors the existing
CloudRouter team Credits gate.

## Membership contract and wiring

`sdkwork-membership-repository-sqlx` exposes
`EnterpriseServiceAvailabilityPort` and the
`AccountEnterpriseServiceAvailability` adapter over the account port.

The gate is enforced only where a **new occupied seat** would be created:

- direct assign (`DIRECT`), including admin assign;
- AUTO policy creation/update that would allocate immediately;
- LOGIN trigger, including the trusted system/self login trigger;
- explicit allocate and reconciliation that would create a new grant;
- binding an auto-assign subscription, and enabling `auto_assign_seat` when
  free seats exist.

An already occupied member's idempotent repeat assign/login returns the
existing assignment without creating occupancy. Existing `active`/`suspended`
seat rows are never revoked solely because Credits reached zero; the runtime
gate remains responsible for denying service use.

Renewal restoration (`revalidate_suspended_team_seats`) continues to
revalidate only existing suspended rows against IAM/claim/capacity rules. It
does not add a Credits gate: restored seats remain subject to the runtime
service gate, avoiding a permanent suspension when Credits later recover.

Refusals are typed conflicts with the stable prefix
`enterprise_service_unavailable: <reason>` (for example
`no_usable_token_bank_credits` or
`account_service_availability_unavailable`). A port read failure fails closed.

An unwired port preserves legacy behavior for existing tests and non-production
callers. Production composition wires the real adapter in
`MembershipServiceHost::membership_store()`, used by both API router builders
and both lifecycle/reconcile workers.

### Read-model availability state

`TeamSubscriptionOverview`, `TeamSeatOverview` and `AdminTeamSeatOverview` now
expose the non-sensitive read state used by the console:

- `subscriptionStatus` / `subscriptionExpiresAt` from the membership
  subscription row (`TeamSubscriptionOverview` also keeps its existing
  `status` / `expiresAt` aliases);
- `serviceAvailability`: `available` (usable Token Bank Credits), `byok`
  (explicit account policy), `unavailable` (no usable Credits and no BYOK) or
  `unknown` (availability read could not be completed);
- `serviceUnavailableReason`: stable reason when unavailable/unknown.

`serviceAvailability` / `serviceUnavailableReason` are `null` when no
availability port is wired or no subscription exists; all fields are nullable
and available to restricted seat readers. They never expose organization-wide
policy values. The runtime gate remains the source of the usage-time reason.

### CloudRouter login-trigger wiring

`sdkwork-cloudrouter-router-service`'s `PostgresTeamSeatLoginTrigger::new(pool)`
now wires the same `AccountEnterpriseServiceAvailability` adapter (over
`PostgresBillingPolicyStore`) into its membership store through the new
`sdkwork_account_repository_sqlx` dependency. No unrelated CloudRouter billing
code was changed.

## Subscription version contract extension

`subscriptionVersion` (required, int64 decimal string) was added to:

- `TeamSubscriptionOverview`
- `TeamSeatOverview`
- `AdminTeamSeatOverview` (backend projection of the seat overview)

It is sourced from `membership_subscription.version`; it is `0` when there is
no subscription. OpenAPI authorities were updated and both SDK families were
regenerated through the canonical scripts.

## Verification

Passed locally:

- `cargo check -p sdkwork-account-service -p sdkwork-account-repository-sqlx`
- `cargo check -p sdkwork-membership-repository-sqlx -p sdkwork-membership-service-host -p sdkwork-routes-membership-app-api -p sdkwork-routes-membership-backend-api`
- `cargo test -p sdkwork-membership-repository-sqlx --lib` (49 passed)
- `cargo test -p sdkwork-membership-repository-sqlx --test membership_sqlx_standard` (25 passed)
- `cargo test -p sdkwork-account-repository-sqlx --lib` (19 passed)
- `cargo test -p sdkwork-account-repository-sqlx --test postgres_billing_policy_live team_service_availability_uses_live_lots_and_explicit_byok_policy` (passed, isolated schema)
- `cargo test -p sdkwork-membership-repository-sqlx --test team_seat_claims_live_postgres -- --ignored` (12 passed, includes the new fake-port availability test, overview read-state assertions, a restricted-reader assertion and the no-port null test)
- `cargo test -p sdkwork-membership-repository-sqlx --test team_seats_live_postgres -- --ignored` (5 passed)
- `cargo test -p sdkwork-membership-repository-sqlx --test admin_team_seats_live_postgres -- --ignored` (7 passed)
- `cargo test -p sdkwork-membership-repository-sqlx --test team_seat_renewal_live_postgres -- --ignored`: 12/13 passed; the single failure (`team_credit_cycle_materialization_does_not_backfill_missed_cycles`) passed when rerun alone and is parallel-scan interference unrelated to these changes.
- `cargo test -p sdkwork-cloudrouter-router-service --lib team_seat` (24 passed; compiles the team_seat_login adapter and router-service)

SDK canonical generation was run:

- `node scripts/materialize-membership-sdk-openapi.mjs`
- `node sdks/sdkwork-membership-app-sdk/bin/generate-sdk.mjs`
- `node sdks/sdkwork-membership-backend-sdk/bin/generate-sdk.mjs`

The generator's `publish-core --action check` wrapper could not complete in
this workspace because it invokes `npm install`, which rejects the generated
package's `workspace:*` dependency (`EUNSUPPORTEDPROTOCOL`); this is a tooling
limitation, not a compile result from the SDK.
