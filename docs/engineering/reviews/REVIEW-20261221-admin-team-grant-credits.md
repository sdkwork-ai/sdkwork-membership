# REVIEW-20261221: Admin team-subscription grant settles team Credits before returning

- Status: implemented; local Rust and live-PostgreSQL verification passed.
- Scope: `sdkwork-membership` only. No Cloud Router, enterprise-admin, API contract or schema change.

## Problem

After Cloud Router's organization admin action "开通席位订阅" granted a team
subscription, the operator immediately assigned a seat and
`POST /app/v3/api/memberships/team/seats` returned:

```text
409 enterprise_service_unavailable: no_usable_token_bank_credits
```

The granted subscription existed, but the organization's Token Bank had no
usable Credits yet.

## Root cause

1. `grant_admin_team_subscription` reuses the paid activation pipeline. Its
   `activate_membership_subscription_records` call runs
   `ensure_team_credit_cycle_in_tx`, which only inserts the current monthly
   `membership_team_credit_posting` row as `pending`. No Token Bank lot is
   written in that transaction.
2. The pending posting is normally posted by
   `process_due_team_credit_postings`, which only the lifecycle worker invokes,
   every `MEMBERSHIP_LIFECYCLE_SWEEP_INTERVAL_SECONDS` (default 300 s).
3. `assign_team_seat_inner` resolves `AccountEnterpriseServiceAvailability`
   before creating the new occupied seat. No usable `acct_token_bank_lot` row
   yet → `NoUsableCredits` → the stable 409 above.
4. `MembershipServiceHost::membership_store()` wired only the availability
   read into the membership store. There was no way for the grant request to
   settle the obligation it had just persisted.

This is a credit-issuance timing defect, not an organization-id projection
defect (that regression was already fixed by the previous round).

## Fix

- `PostgresCommerceMembershipStore` now accepts an optional account-owned
  `AccountTokenBankLotPort` (`with_team_credit_lot_port`). Production
  composition in `MembershipServiceHost::membership_store()` wires the shared
  `PostgresCommerceAccountStore`; unwired stores keep the legacy sweep-only
  behavior.
- After the admin grant transaction commits, `grant_admin_team_subscription`
  calls a targeted `settle_team_credit_postings_for_subscription` through that
  port before reloading and returning the subscription. The idempotent replay
  path re-runs the same settlement, so a retry recovers a committed grant whose
  inline settlement did not complete.
- The targeted settle re-uses the sweep's primitives: the claim advisory
  lock/lease, the per-subscription grant fence (`lock_team_credit_subscription`)
  and the same `grant_token_bank_lot` receipt/marking path, extracted into
  `settle_claimed_team_credit_postings`. A concurrent lifecycle sweep either
  posts first (the targeted path re-reads under the same fence and skips) or
  waits for the identical idempotent grant.
- The periodic worker remains the retry path for posting failures and for
  later monthly cycles. No new table, migration or API operation was added.

## Verification

| Command | Result |
| --- | --- |
| `cargo test -p sdkwork-membership-repository-sqlx --test admin_team_subscription_grant_live_postgres -- --ignored` | 4 passed, including the new `operator_grant_issues_usable_token_bank_credits_before_the_next_seat_assignment` |
| `cargo test -p sdkwork-membership-repository-sqlx --lib` | 55 passed |
| `cargo check -p sdkwork-membership-service-host -p sdkwork-routes-membership-backend-api -p sdkwork-routes-membership-app-api -p sdkwork-api-membership-assembly` | passed |
| `cargo test -p sdkwork-membership-repository-sqlx --test team_seat_renewal_live_postgres -- --ignored real_account_token_bank_lot_port_receives_one_team_cycle_grant` | 1 passed |

The new live-PostgreSQL regression configures `seat_credit_monthly_amount=2000`
for the team package, grants 8 seats, and asserts without running the worker
that the monthly posting is `posted`, the `acct_token_bank_lot` holds
`16000/16000`, and the very next `assign_team_seat` succeeds.

### Pre-existing failures observed

`cargo test -p sdkwork-membership-repository-sqlx --test membership_sqlx_standard`
gives 22 passed and 3 failed. They are not caused by this change and occur in
untouched files/regions (the working tree uses CRLF because `core.autocrlf` is
true):

- `commercial_seat_scope_...` and `team_seat_licensing_...` compare an
  `include_str!` source against LF-only snippets. After normalizing CRLF to LF,
  the expected `async fn export_team_seats(` and
  `SELECT CAST(id AS TEXT) AS id, ... CAST(assigned_at AS TEXT) AS assigned_at`
  snippets are present in `postgres.rs`.
- `organization_login_binds_...` expects
  `AND ms.organization_id = CAST($3 AS TEXT)` in `purchase_refund.rs`, while
  the committed file already uses
  `AND ms.organization_id IN (CAST($3 AS TEXT), CAST($4 AS TEXT))` from the
  earlier organization-id fix. Neither file is modified by this change.

## Residual risk

- Paid team purchase fulfillment and seat expansion still create their credit
  postings through the same pending row; their settlement remains on the
  lifecycle sweep. This change only makes the operator grant's own issuance
  immediate, which is the reported flow.
- A settlement failure is recorded on the posting (and retried by the sweep or
  an idempotent grant replay); the grant itself stays committed, matching the
  worker's existing failure semantics.
