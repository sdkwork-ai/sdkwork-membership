# 2026-12-20 Team seat organization-id regression audit

Incident: `POST /app/v3/api/memberships/team/seats` returned 409
`enterprise_service_unavailable: account_service_availability_unavailable`
for every new seat occupancy.

Root cause class: membership stores the verified IAM organization subject as
text (`iamorg-<uuid>`), while account-owned tables key the organization scope by
the canonical numeric projection (`sdkwork_utils_rust::organization_scope_id`).
Passing the raw text to an account port that parses `i64` failed, and the
membership adapter collapsed every account error into a stable but misleading
`account_service_availability_unavailable` reason.

## Findings fixed

| # | Location | Defect | Fix |
| --- | --- | --- | --- |
| 1 | `enterprise_service_availability.rs` `AccountEnterpriseServiceAvailability` | Raw `iamorg-…` organization id handed to account `team_service_availability`, whose `parse_subject_i64` rejects it; every new seat occupancy 409s with `account_service_availability_unavailable`. | Project with `sdkwork_utils_rust::organization_scope_id` before calling account; added regression tests for text-plane and numeric ids. |
| 2 | `postgres.rs` `parse_membership_numeric_organization_scope` (admin team grant) | `parse::<i64>().unwrap_or(0)` silently turned every `iamorg-…` organization into tenant sentinel `0`; the grant's numeric membership subject was therefore wrong. | Use the canonical organization scope projection. |
| 3 | `postgres.rs` `insert_admin_team_grant_change_log` | `membership_change_log.organization_id` stored the numeric projection (0 before fix) instead of the raw organization subject used by team reads. | Store the raw verified organization id. |
| 4 | `postgres.rs` `insert_seat_expansion_change_log` | The `seat_purchase` audit row for paid seat expansion stored `command.subject.organization_id` (numeric projection), so seat audit queries filtered by the raw team organization could not see it. | Bind `expansion.organization_subject_id`. |
| 5 | `routes-membership-backend-api/src/admin_router.rs` `resolve_admin_organization_target/filter` | An ORGANIZATION login's numeric projection was treated as the team resource id: a raw `iamorg-…` target was rejected as a mismatch and an omitted target returned the numeric scope, which matches no `membership_*` team row. | Carry the raw server-resolved organization subject on `AdminMembershipSubject.organization_subject_id` and use it for the target/own comparison and list filter. |

## Surfaces rechecked with no conversion defect found

- App membership team routes (`teamSubscription.*`, `teamSeats.*`, policies,
  blacklist, overview, export, audit, bulk release, policy disposition) resolve
  the team scope from the raw principal organization id and pass that text
  scope to the store.
- `bind_team_subscription`, seat assignment/revocation/allocation/reconciliation
  and policy paths use the raw `AppMembershipTeamScope.organization_id`; the
  availability adapter now projects only at the account boundary.
- Seat lifecycle audits from assign/revoke/bulk release/policies/shrink/system
  rows already use the raw organization id.
- `team_credit.rs` already projected raw organization ids for the account lot
  port (`account_organization_id`).
- Order app-api seat checkout/seat-shrink resolve the raw organization from the
  verified context; `sdkwork-order-integration-membership` projects it to the
  numeric `AppMembershipSubject.organization_id` while carrying the raw
  `organization_subject_id` for membership storage.
- Shared membership PC subscription components and enterprise-admin team
  services keep organization/user/subscription/policy ids as strings; the only
  numeric conversion is the catalog package `id`, which is the API's int64
  `external_id` (not the text storage primary key).
- Seat OpenAPI DTOs declare `organizationId`, `userId`, `policyId`,
  `subscriptionId` etc. as unpatterned strings; only `planId`/`packageId`
  (int64 external ids) declare `format: int64` with a decimal-string pattern.

## Verification

```text
cargo test -p sdkwork-membership-repository-sqlx --lib --offline
  -> 54 passed; 0 failed

cargo test -p sdkwork-routes-membership-backend-api --lib --offline
  -> 9 passed; 0 failed (includes the new raw-iamorg organization-login test)

cargo test -p sdkwork-membership-repository-sqlx --tests --no-run --offline
  -> all integration test targets compiled
```

`AdminMembershipSubject` is no longer `Copy` (it now carries the raw subject).
All lib/test constructions in this repository were updated.
