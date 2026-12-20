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

## Round 2: team purchase / fulfillment / renewal chain

| # | Location | Defect | Fix |
| --- | --- | --- | --- |
| 6 | `postgres.rs` `activate_membership_purchase` | Paid team fulfillment looked up the pending `membership_subscription` row by the numeric `subject.organization_id`; a team row keys `organization_id` on `iamorg-…`, so activation reported "pending activation was not found". Admin grants bypassed this lookup, which hid the defect. | `FulfillMembershipPurchaseCommand` now carries the raw `organization_subject_id` from the order; the lookup uses `membership_organization_subject_text` (raw subject when present, numeric scope for personal/legacy rows). |
| 7 | `postgres.rs` `load_fulfillment_outcome_by_idempotency`, paid-fulfillment `period_exists`, `load_purchase_outcome_by_idempotency`, `purchase_refund.rs` `load_previous_subscription` | Same numeric-organization filter on `membership_subscription.organization_id`; a team order could be treated as "not reserved" (re-reserved) or fail replay detection, and a renewal snapshot could silently be `None`. | Use the same effective organization text in all four queries (raw subject for team, numeric fallback). |
| 8 | `routes-membership-app-api/router.rs` `build_submit_purchase_command` | The app purchase reservation always set `organization_subject_id: None`, so a team purchase through the membership app stored the numeric organization scope instead of the raw `iamorg-…` subject. | Pass the raw verified principal organization subject into the purchase command. |
| 9 | `sdkwork-community` `sdkwork-community-commerce-membership-embedded` | Embedded service subject used `scope.organization_id().parse::<i64>()`, dropping string-plane organization ids to the configured fallback; the `AdminMembershipSubject` field addition needed the same raw/number pairing. | Project with canonical `organization_scope_id`, keep raw `organization_subject_id`, and clone the now non-`Copy` subject in `service_subject()`. |

## Round 3: personal-plan safety of the raw organization subject

The round-2 queries initially matched only the effective (raw) organization text. A personal
purchase placed from an organization-scoped session also carries a raw `organization_subject_id`
in its order, while personal `membership_subscription` rows keep the numeric organization scope.
Restricting to the raw value would have broken personal fulfillment/replay in that session.

The activation, reservation-exists, replay/idempotency and previous-subscription queries now
match both representations (`organization_id IN (raw, numeric)`) with the token predicates kept
intact. Team rows match their raw `iamorg-…`, personal/legacy rows match their numeric scope.
The round-1/2 guarantees remain: team audit rows still store the raw subject.

## Operation coverage checklist

- App API (24 operations): `teamSubscription.retrieve|bind|shrink`, `teamSeats.list|create|retrieve|delete|allocate|reconcile|login|export|bulkRelease|policy.update`,
  `teamSeatPolicies.list|create|update|delete`, `teamSeatUnmetCandidates.list`,
  `teamSeatBlacklist.list|create|delete`, `teamSeatAudit.list`,
  `teamSeatPolicyDisposition.delete`, `teamSeatOverview.retrieve`.
  All resolve the team scope from the raw verified principal organization and pass it as text.
- Backend API (24 operations): `teamSubscriptions.list|grant|shrink`,
  `teamSeats.list|create|retrieve|delete|allocate|reconcile|login|export|bulkRelease|policy.update`,
  `teamSeatPolicies.list|create|update|delete`, `teamSeatUnmetCandidates.list`,
  `teamSeatBlacklist.list|create|delete`, `teamSeatAudit.list`,
  `teamSeatPolicyDisposition.delete`, `teamSeatOverview.retrieve`.
  Tenant operators must pass the explicit raw target; organization logins use their raw
  `organization_subject_id` (fixed in round 1) instead of the numeric projection.
- Order app API (2 operations): team checkout `POST /app/v3/api/memberships/orders`
  and `POST /app/v3/api/memberships/orders/seat_shrink`. Both use the raw session organization
  and the membership integration projects only the numeric subject while carrying the raw subject.
- Enterprise-admin PC team service + shared membership-pc-subscription team UI: organization,
  user, subscription, policy and department ids travel as strings; only catalog package id
  (int64 `external_id`) and seat/rank counters are numeric. `seatAccess` blocks unknown/unavailable
  service availability.
- IAM enterprise seat console service: `seatId`, `userId`, `organizationId`, `departmentId`,
  `policyId`, `orderId`, `tenantId` are all strings with no numeric conversion; backend IAM
  seat admin has no organization/department i64 parse.

### ID-shape checks from production data

- `iam_organization.id`: 5 of 6 active organizations are `iamorg-<uuid>`.
- `iam_department.id`: 12 of 48 are `iamdept-<uuid>`; seat policy / source-claim / unmet-candidate
  code carries every department id as text and has no `i64` parse.
- `iam_user.id`: numeric for normal users; only `system` and a disabled repair operator are
  non-numeric. Seat assignment/revocation/blacklist/audit code carries user ids as text and
  never parses them into an integer. `AppMembershipSubject.user_id: i64` is the membership
  account model (numeric snowflake login users), not a seat resource identifier.
- `membership_subscription.plan_id` is the text storage id (`plan-team-starter`), while the
  API `planId` is a plan rank and `packageId` is the int64 catalog `external_id`; both are
  documented DTO semantics, not crossed with the text storage primary keys.

## Cross-module organization ID audit (login / IAM / admin)

- **IAM login / register / session context**: IAM keeps `organization_id` as the raw opaque
  string end to end (session claims, organization membership, admin queries); no numeric
  conversion was found in IAM routes or repositories. Verification-code challenges use the
  tenant-level organization `"0"`, and `parse_iam_sql_organization_id` is the canonical
  projection used by numeric-SQL consumers (cloudrouter/models): numeric ids pass through,
  `iamorg-…` maps deterministically, blanks/negatives are rejected.
- **account**: `org_id_from_option` (27 organization-scope call sites across accounts, holds,
  Token Bank lots, points, billing history and billing policies) used a strict `i64` parse
  while the app/backend runtime subject carries the raw IAM organization. Fixed centrally
  with `organization_scope_id`; `team_service_availability`'s direct parse now uses the same
  helper. `sdkwork-account` commit `27cd1bd` (same change observed from the concurrent
  session), account repository lib 20 passed.
- **merchandise**: `WebRuntimeSubject.organization_id` passed the raw `iamorg-…` into
  commands whose numeric scope is validated with `parse_id`. The web/app subject boundary now
  projects through `organization_scope_id`; `sdkwork-merchandise` commit `062ff55`,
  web-support lib 13 passed.
- **cloudrouter / models / memory / llm / knowledgebase / deployments / image / aiot / cms /
  forum / prompts / im / voice / mail / promotion / search**: numeric-scope bootstraps already
  call `organization_scope_id` or receive `TrustedRequestSubject` via the IAM SQL projection;
  checked. `audio`, `partner`, `documents` have numeric org models but no raw-principal
  organization derivation (no change needed).
- **enterprise-admin / account / cloudrouter / membership frontends**: no
  `Number(organizationId)` / `parseInt(organizationId)` conversions; only string sentinel
  comparisons (`"0"`). IAM enterprise seat console keeps all seat/user/org/department ids
  as strings. Admin IAM role pages only compare `organizationId === "0"` for the platform
  system-role sentinel.

## Fail-closed organization claim resolution (no silent fallback to 0)

Policy: a **missing** organization claim keeps the legitimate tenant-level sentinel `0`
(or blank/`"0"`), but a **present organization claim that cannot be projected must reject
the credential/request** — never fall back to `0`.

- **forum / prompts legacy access-token readers**: JWT and `key=value` token organization
  claims now go through canonical projection; present-but-invalid claims return `None`
  (unauthenticated) instead of `unwrap_or(0)`. Valid `iamorg-…` claims project to their
  numeric scope. Forum commit `8c26525` + test `0972411`; prompts `027a725` + `be00723`.
  Forum lib 5 passed, prompts lib 7 passed.
- **cloudrouter web_bridge**: `parse_legacy_subject_organization_id` now returns an
  `Option<i64>`; missing/blank is `0`, an invalid present claim returns `None` so the
  `TrustedRequestSubject` projection fails closed (401) instead of moving the caller to
  the tenant-level lane. Commit `1ca11678b`, `sdkwork-cloudrouter-http` check passed.
- **agents app read gate**: the caller organization scope is parsed via
  `organization_id_u64()`; a malformed scope returns `false` (deny) instead of comparing
  as organization `0`. Commit `545fa30`.
- Other scan hits were legitimate: `Option<i64>` organization fields whose `0` is the
  explicit tenant sentinel, or string columns where `unwrap_or("0")` means "no organization
  set" (not a failed parse), or the search multipart id fields which are parsed but not
  used for authorization scope.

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
- Team order fulfillment/activation/idempotency and renewal snapshot paths now use the
  same effective organization text as the subscription rows (see round 2).

## Verification

```text
cargo test -p sdkwork-membership-repository-sqlx --lib --offline
  -> 55 passed; 0 failed

cargo test -p sdkwork-routes-membership-backend-api --lib --offline
  -> 9 passed; 0 failed (includes the new raw-iamorg organization-login test)

cargo test -p sdkwork-membership-repository-sqlx --tests --no-run --offline
  -> all integration test targets compiled

cargo test -p sdkwork-routes-membership-app-api --lib --offline
  -> 8 passed; 0 failed

cargo test -p sdkwork-community-commerce-membership-embedded --lib --offline
  -> 2 passed; 0 failed
```

`AdminMembershipSubject` is no longer `Copy` (it now carries the raw subject).
All lib/test constructions in this repository were updated.
