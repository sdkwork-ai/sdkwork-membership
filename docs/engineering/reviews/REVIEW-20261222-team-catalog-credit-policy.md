# REVIEW-20261222: Team catalog credit policy backfill

- Status: fixed in production data; seed, forward migration and regression test added.
- Scope: `sdkwork-membership` catalog seed/migration and seed regression test.
  No API contract, runtime route or CloudRouter source change.

## Problem

After an operator granted an organization a team subscription in CloudRouter,
`POST /app/v3/api/memberships/team/seats` failed with:

```text
409 enterprise_service_unavailable: no_usable_token_bank_credits
```

The production `membership_package` rows for all 12 seeded team packages had
`seat_credit_monthly_amount = NULL` and `seat_credit_policy_version = NULL`.
The admin grant copied those NULLs into the frozen `membership_team_term`
snapshot, so `ensure_team_credit_cycle_in_tx` returned early before creating a
schedule, cycle or `monthly_base` posting. No account Token Bank lot existed,
and the availability gate therefore refused the first seat allocation.

The immediate-settlement change from
`REVIEW-20261221-admin-team-grant-credits.md` was present in the deployed
runtime, but it can only settle an obligation that the activation pipeline
created. With the catalog policy missing there was no posting to settle.

## Root cause

`database/seeds/common/002_team_catalog.sql` seeded the team plans, packages
and per-period membership points, but never wrote the two monthly seat-credit
policy columns added by migration `0017_membership_team_term`. No forward
migration backfilled existing catalogs or the team terms already captured
from them, and the existing grant regression test configured the package
columns itself, masking the seed defect.

## Fix

- Seed every canonical team package with
  `seat_credit_monthly_amount = 2000` and
  `seat_credit_policy_version = 'team-credit-v1'`, and overwrite both columns
  on re-seed so the catalog converges.
- Add `0025_membership_team_catalog_credit_policy` to backfill missing
  `(NULL, NULL)` pairs on the 12 canonical team packages and on the current
  team-term snapshots captured from those packages. Configured custom rows
  are untouched.
- Extend the team-seed parser regression to require both policy columns on all
  12 packages.
- Production repair applied the same policy pair to the 12 package rows and
  the existing team term, then let the running lifecycle worker issue and post
  the current cycle (3 seats x 2000 = 6000 Credits).

## Verification

| Check | Result |
| --- | --- |
| `cargo test -p sdkwork-membership-repository-sqlx --test membership_sqlx_standard team_packages_publish_a_monthly_seat_credit_policy -- --exact` | 1 passed |
| `cargo test -p sdkwork-membership-repository-sqlx --test membership_sqlx_standard team_packages_grant_ten_points_per_cny_of_price -- --exact` | 1 passed |
| Production `membership_team_credit_posting` | `monthly_base`, amount `6000`, `status=posted`, `attempts=1`, no `last_error` |
| Production `acct_token_bank_lot` | `team_seat_credit`, organization scope `2904049576270590581`, granted `6000`, remaining `6000`, reserved `0`, expires `2027-01-20` |

Production repair backup: `/home/ubuntu/backups/team-credit-policy-20261222T024242Z/`
on `api.birdcoder.com`.

## Residual risk

Subscriptions granted before the catalog policy existed may already carry the
legacy `benefit-daily-points` entitlement/account in addition to the newly
issued Token Bank Credits. The production repair intentionally did not revoke
that already-granted historical membership entitlement; it is a separate
ledger. If product requires a single credit ledger for backfilled
subscriptions, reconcile or revoke the legacy grant as an explicit operator
decision rather than as part of this outage fix.
