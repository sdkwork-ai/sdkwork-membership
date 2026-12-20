# REVIEW-20261221: Operator (admin) team seat expansion

- Status: implemented; membership Rust and live-PostgreSQL verification passed.
- Scope: `sdkwork-membership` admin backend operation, contract, generated SDK and tests.
  The Cloud Router organization-admin entry is reviewed in
  `sdkwork-cloudrouter/docs/engineering/reviews/REVIEW-20261221-admin-organization-seat-expansion.md`.

## Problem

An organization whose team Token Bank Credits were consumed needed a fast way for a
platform operator in Cloud Router's organization admin to add capacity without
creating an order or collecting a payment.

Existing capabilities did not cover this:

- `teamSubscriptions.grant` opens a new subscription; on an existing subscription the
  seat total must equal `seats_purchased` (renew/extend never changes seats).
- `teamSubscriptions.shrink` only lowers seats.
- the admin seat operations assign/release/reconcile occupancy and never purchase seats.

## Decision

Add a dedicated operator backend operation:

`POST /backend/v3/api/memberships/team_subscriptions/expand_seats`
→ `teamSubscriptions.expandSeats`, permission `commerce.memberships.manage`.

Request (`AdminTeamSubscriptionExpandSeatsRequest`):

```json
{
  "organizationId": "iamorg-...",
  "seats": "3",
  "reason": "quota rescue",
  "idempotencyKey": "..."
}
```

`seats` is the number of **additional** seats and is an int64 decimal string on the
wire. The response is the existing `AdminTeamSubscriptionItem`.

### Repository semantics

`expand_admin_team_subscription_seats`:

1. validates the organization through the IAM directory port and requires the tenant's
   active, bound team subscription with a current team term;
2. locks the subscription row, rejects stale concurrent writes, and enforces the team
   term's immutable `seat_ceiling` on `seats_purchased + seats`;
3. grows `seats_purchased` and records the same `seat_purchase` audit shape as a paid
   expansion with the extra metadata:
   `mode=admin_team_seat_expansion`, `seats`, `previousSeats`, `totalSeats`,
   `requestId`, `organizationId`, `operatorNote`;
4. calls the same credit helpers as the paid `add_seats` path:
   `ensure_team_credit_cycle_in_tx` then `record_team_expansion_credit_in_tx`, so the
   added seats receive a prorated share of the current cycle's team Credits for the
   remaining cycle time (and no second base grant);
5. after commit, immediately settles the subscription's pending team-Credit postings
   through the account Token Bank lot port (the same helper the operator grant uses),
   so a quota-rescue expansion is usable in the same admin request;
6. is idempotent per tenant + organization + `requestId`. A replay returns the already
   expanded subscription, re-settles pending Credits, and never adds seats or issues a
   second Credit obligation. Reusing a key with a different seat count returns
   `admin_seat_expansion_idempotency_conflict`.

No new table, column, migration or public enum value was added. The audit reuses the
existing `seat_purchase` action and `membership_change_log` row.

## Verification

| Command | Result |
| --- | --- |
| `cargo test -p sdkwork-membership-repository-sqlx --lib` | 55 passed |
| `cargo test -p sdkwork-membership-repository-sqlx --test admin_team_subscription_grant_live_postgres -- --ignored` | 5 passed (includes `operator_seat_expansion_adds_seats_and_prorates_current_cycle_credits`) |
| `cargo test -p sdkwork-routes-membership-backend-api --test backend_route_registration team_subscription_expand_seats_is_registered_with_manage_permission` | passed |
| `cargo check -p sdkwork-membership-service-host -p sdkwork-routes-membership-backend-api -p sdkwork-routes-membership-app-api -p sdkwork-api-membership-assembly` | passed |
| `node ../sdkwork-specs/tools/check-api-operation-patterns.mjs --workspace .` | only the pre-existing `visibleOnStorefront` query-name findings; no expansion findings |
| `node ../sdkwork-specs/tools/check-api-response-envelope.mjs --workspace .` | passed |

The live PostgreSQL regression covers: base grant 5 seats × 2000 credits; operator
expansion +3 seats; returned `seatsPurchased=8`; a `posted` expansion posting with a
prorated amount in `(5000, 6000]`; the account lot total equals base + expansion; the
admin audit fields; replay adds neither seats nor a second posting/audit; a different
seat count under the same key conflicts; and expansion above the term ceiling is
refused without changing seats.

### Pre-existing failures observed

`backend_route_registration` reports 11 passed / 1 failed:
`admin_team_seat_handlers_scope_by_request_and_principal` expects the older
`require_admin_organization_id(` helper text in handlers that now call
`resolve_admin_organization_target(`. Those handlers were not changed by this work;
the new `team_subscription_expand_seats_is_registered_with_manage_permission` test
passes.
