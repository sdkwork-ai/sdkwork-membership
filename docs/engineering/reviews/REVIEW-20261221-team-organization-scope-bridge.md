# REVIEW-20261221: Team organization scope bridge for trusted gateway adapters

> 历史记录（2026-12-30 更新）：Cloud Router 计费主体与团队席位准入已改为直接读取
> 权威 IAM `iam_organization_membership`；`iam_gateway_membership` 投影已由
> `sdkwork-cloudrouter` migration `0087_retire_iam_gateway_membership` 删除。

- Status: implemented; membership repository unit test and downstream Cloud Router
  regression passed.
- Scope: `sdkwork-membership-repository-sqlx` public read helper only. No schema,
  migration or API contract change.

## Problem

Membership team rows key `membership_subscription.subject_id` / `organization_id`
and `membership_seat_assignment.organization_id` on the raw verified IAM
organization subject (`iamorg-<uuid>`). The Cloud Router gateway's API-key billing
subject projection and `iam_gateway_membership` table only carry the canonical
numeric organization scope (`sdkwork_utils_rust::organization_scope_id`).

Cloud Router's LOGIN department-seat trigger and its seat-admission SQL previously
equated the numeric gateway scope with the raw membership column values. For a
string-plane organization the comparison never matched: the login trigger could
not find the team organization, and an otherwise valid active seat was reported as
`SeatNotAssigned`.

## Fix

`resolve_team_organization_subject_by_scope(pool, tenant_id, organization_scope_id)`
is a read-only helper exported from `sdkwork-membership-repository-sqlx`. It reads
the tenant's bound organization subscription subjects and returns the candidate
whose canonical `organization_scope_id` equals the requested numeric scope. The
comparison is done through the same one-way projection used everywhere else; the
raw subject is never guessed or inverted.

The helper keeps the tenant filter on the query and only returns a non-empty raw
subject. Invalid tenant/scope inputs return `None`. It is intended for trusted
runtime adapters (the Cloud Router login-trigger adapter calls it before invoking
membership's `SystemTeamSeatLoginCommand`).

## Verification

- `cargo test -p sdkwork-membership-repository-sqlx --lib organization_subject_matches_scope`
  → passed.
- `cargo test -p sdkwork-membership-repository-sqlx --lib` → passed.
- `cargo check -p sdkwork-membership-repository-sqlx` → passed.
- Cloud Router seat-admission / billing regression tests pass after the adapter
  change (see `sdkwork-cloudrouter` review).
