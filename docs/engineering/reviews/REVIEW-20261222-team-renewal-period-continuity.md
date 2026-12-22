# REVIEW-20261222: Team renewal period continuity and current-term readers

- Status: implemented; unit, contract and live-PostgreSQL regressions passed.
- Scope: `sdkwork-membership-repository-sqlx` period pointer persistence,
  lifecycle period promotion, and time-bounded team-term/credit readers.
  No API contract, SDK or schema change.

## Problem

An admin renewal of a still-running team subscription writes a future period
starting at the current expiry, but the persistence update moved
`membership_subscription.current_period_id` to that future period immediately.
Time-bounded readers (`load_current_team_term`, team-credit load/worker scans)
then saw no period covering `now`, so an immediate seat expansion after renewal
failed with `team_subscription_inactive` and the expansion credit obligation
could not be recorded. The old period also stayed active indefinitely.

## Changes

- Renewing a still-running term keeps `current_period_id` on the live licensed
  period; a renewal after expiry starts now and still switches immediately.
- The membership lifecycle sweep promotes a purchased period to
  `current_period_id` when it actually starts and marks the superseded ended
  period expired.
- `load_current_team_term`, `load_team_credit_subscription`, and the periodic
  team-credit cycle scan resolve the active period covering the requested
  instant, rather than assuming `current_period_id` always covers `now`.
- The admin grant live suite now verifies renewal keeps the live period, writes
  both periods and both policy-complete team terms, supports immediate admin
  expansion with a posted expansion credit obligation, and promotes/expires the
  periods at the renewal boundary.
- The same live suite proves recovery from an exhausted team Credits wallet:
  assignment is refused with `no_usable_token_bank_credits`, immediate admin
  expansion adds usable prorated Credits and a posted obligation, and the
  subsequent seat assignment succeeds.

## Verification

| Command | Result |
| --- | --- |
| `cargo test -p sdkwork-membership-repository-sqlx --lib --test membership_sqlx_standard --no-fail-fast` | 57 library + 26 standard tests passed |
| `cargo test -p sdkwork-membership-repository-sqlx --test admin_team_subscription_grant_live_postgres -- --ignored --test-threads=1` | 7 passed |
| `cargo test -p sdkwork-membership-repository-sqlx --test team_seat_renewal_live_postgres -- --ignored --test-threads=1` | 13 passed |
| `cargo test -p sdkwork-routes-membership-backend-api --lib --no-run` | compiled |

## Second regression pass

The second pass found three more lifecycle-boundary defects:

- Ordered (paid) seat expansion compared the quote to the pointer column and
  updated with `AND current_period_id = ...`; at the renewal boundary before
  the sweep promoted the pointer, a valid new-period quote failed as stale.
  The expansion path now derives the period covering the paid instant, matches
  it against the immutable term quote, and updates only by subscription id and
  optimistic version.
- Team shrink still joined `membership_period.id = current_period_id`, so it
  could not resolve a new period covering `accepted_at` before promotion and
  could misclassify that period as future. It now resolves the active covering
  period and records that period on the receipt and credit-cap obligation.
- Admin grant compared `expires_at::text` with the command timestamp as
  strings. It now compares parsed UTC instants, avoiding a misclassification at
  the exact expiry second.
- Added live regression
  `shrink_uses_the_covering_period_before_lifecycle_promotion`.

Additional verification:

| Command | Result |
| --- | --- |
| `sdkwork-membership-repository-sqlx` library tests | 57 passed |
| `membership_sqlx_standard` | 26 passed |
| admin grant + team renewal live suites (serial) | 7 + 14 passed |
| `membership_purchase_refund_live_postgres` live suite | 9 passed |
