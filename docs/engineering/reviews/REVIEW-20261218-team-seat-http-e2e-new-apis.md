# REVIEW-20261218: newer team-seat HTTP APIs — live HTTP to generated-SDK evidence

Status: verified on a disposable PostgreSQL schema; closes the live HTTP / generated-SDK
evidence gap for the seat list filters, detail/history, audit list, bulk release,
policy disposition delete result, overview read-state fields and the service-availability gate.
Owner: `sdkwork-membership` (app HTTP routes, seat store, IAM directory SQL), with
`sdkwork-enterprise-admin` (generated membership app SDK + team-seat service, generated
order app SDK request shape).
Date: 2026-12-18
Task: `tree-63966e0824585648` / `release-regression-audit`
Prior round: `REVIEW-20261218-team-seat-http-e2e.md` (restricted/export-only routes).

## 1. Scope and changed files

Round scope is test coverage plus the narrow production fixes the live tests proved necessary.
No schema, authorization policy or generated SDK source was hand-edited in this round.

- New: `crates/sdkwork-routes-membership-app-api/tests/team_seat_flows_http_e2e_live_postgres.rs`
  (two `#[ignore]` live tests; one raw HTTP test, one generated-SDK-vitest test)
- Edited test fixture: `crates/sdkwork-routes-membership-app-api/tests/team_seat_http_e2e_live_postgres.rs`
  (adds the IAM columns the current directory adapter reads: `iam_user.phone`, BIGINT
  `iam_department_closure.depth`; no assertion was loosened)
- New: `apps/sdkwork-enterprise-admin-pc/packages/sdkwork-enterprise-admin-pc-admin-subscription/tests/teamSeatsSdkLiveHttpNewApis.live.test.ts`
  (real generated membership app SDK + team-seat service; also generated order app SDK
  seat-shrink request shape against a live local stub HTTP server)
- `crates/sdkwork-routes-membership-app-api/src/lib.rs`: export
  `app_membership_router_with_store` so the live router can carry the real
  `PostgresCommerceMembershipStore` with an injected test availability port.
- `crates/sdkwork-routes-membership-app-api/src/router.rs`:
  - `map_team_service_error`: `seat_audit_full_scope_required` is now 403 with that reason;
    `enterprise_service_unavailable` is now 409 with that reason (detail keeps the
    account reason, e.g. `no_usable_token_bank_credits`); `invalid_seat_filter` and
    `invalid_bulk_release` are typed 400 reasons.
  - `revoke_team_seat` restored `finish_api_no_content` (204), matching the OpenAPI
    204 response. The working tree had drifted to `finish_api_json` (200 with `data:null`),
    which the existing live E2E caught.

## 2. What is real in the run

| Layer | Reality |
| --- | --- |
| PostgreSQL | Real local PostgreSQL 16.4 on `127.0.0.1:55471`, one unique disposable schema per test, created and `DROP ... CASCADE`d by the test. Membership baseline + migrations 0004, 0005, 0014–0021. The IAM side is a minimal hand-built mirror of exactly the columns `SqlxIamOrganizationDirectory` selects/seeds for this path (real SQL, not the full IAM baseline). |
| HTTP route | Real axum membership app router (`app_membership_router_with_store`) per request; real `with_web_request_context(WebFrameworkLayer)`, the generated app route manifest, `ManifestAuthorizationPolicy`, dual-token auth, request context, JSON body guard. |
| Credentials | Real `Authorization: Bearer <auth_token>` + `Access-Token: <access_token>` headers. Anonymous/mismatched pairs fail 401 (covered by the prior live test and still passing). |
| Authorization | Real `PostgresCommerceMembershipStore` and `SqlxIamOrganizationDirectory` querying seeded IAM tenant/user/organization/department/role/permission/binding rows. Role, permission and management scope are resolved from SQL on every request. The test proves department-scoped read/manage keeps out-of-scope rows hidden, full-org audit is denied to the restricted role, and ordinary membership/application-order permissions are denied every new seat operation. |
| Seat store | Real production store (`PostgresCommerceMembershipStore`), including source claims, policies, bulk-release replay, audit and disposition counts. |
| Generated SDK | Real `@sdkwork/membership-app-sdk` `createClient` (current workspace source) + `createEnterpriseAdminTeamSubscriptionService`, run by Vitest in a separate process over a real `127.0.0.1` TCP listener serving the same router. No fake SDK, no raw fetch, no hand-built auth headers. |
| Order shrink | Real `@sdkwork/order-app-sdk` generated client + `createEnterpriseAdminTeamCheckout(...).seatShrink` against a live local Node HTTP stub order server. The stub records the generated request and returns a typed success envelope. This proves request path/method/body/idempotency header/auth header shape only. |

Substitutions (all test-only, none weaken production authorization or tenant scope):

- `TestPrincipalResolver` maps fixed token pairs to the canonical production-shaped
  `WebRequestPrincipal`; production JWT signature/issuance verification is not exercised.
  Permissions and management scope remain live IAM SQL decisions.
- `FakeServiceAvailability` is a toggleable test double for the account-owned
  availability **decision** (`CreditsAvailable` / `Unavailable { no_usable_token_bank_credits }`).
  Membership's real gate calls the port on new occupancy; the real account repository
  (`PostgresBillingPolicyStore::team_service_availability`) and account tables are not used.

## 3. Verified behaviours (new raw HTTP test)

- Overview read state: `subscriptionVersion` is the decimal string of
  `membership_subscription.version`; `subscriptionStatus=active`;
  `subscriptionExpiresAt` carries 2099 expiry; `serviceAvailability=available`,
  `serviceUnavailableReason=null` when available, `unavailable` + reason during outage;
  `managementScope`, `inScopeSeatsUsed`, `seatsUsed`, `seatsPurchased` match the fixture.
- `GET /team/seats`:
  - restricted total 4 vs full total 5; out-of-scope user 5 never appears for the
    department-scoped caller;
  - `state=active|suspended`, `source=direct|dept_auto|dept_login|external`,
    `q=Member 2|one-6|user7@example.com|13800000004|member7` all filter correctly;
  - `state=active&page=1&page_size=2` → total 3, 2 items, `hasMore=true`; page 2 → total 3,
    1 item, `hasMore=false` (total is scope-filtered before pagination);
  - identity projection is scoped and masked: `memberName`, `memberUsername`,
    `memberOneId`, `memberEmail=u***@example.com`, `memberPhone=138****0002`;
    raw email/phone never reach the wire; `firstSource`/`supportingSources`/`primarySource`/
    `supportingCount` are present; invalid state/source → 400 `invalid_seat_filter`.
- `GET /team/seats/{userId}` detail/history:
  - in-scope 2/4/6/7 → 200 with `firstSource` (`direct`/`dept_auto`/`dept_login`),
    current assignment (masked identity), assignment history, source claim history and
    change log; user 4 detail is `suspended`;
  - out-of-scope 5 and nonexistent 999999999 produce identical 404
    `seat_assignment_not_found` (correlation fields removed before comparison); full actor
    can read user 5.
- `GET /team/seats/audit`: full-organization actor → 200 with `pageInfo.totalItems` equal to
  the DB count of `seat_%` change-log rows, 2 items/page, `hasMore` correct, and entries
  carrying action/outcome/reason/user/actor/scope/batchId/detail/createdAt/subscriptionId.
  Later audit pages include `seat_bulk_release` skipped (`detail.reason=auto_assigned`),
  failed (`not_in_scope`, same `batchId`), `seat_policy_delete` and `seat_assign`.
  Restricted read+manage role → 403 `seat_audit_full_scope_required`, platform code 40301.
  Ordinary membership/app-order role → 403 `seat_management_forbidden` on the new
  list/detail/audit/bulk/delete operations.
- `POST /team/seats/bulk_release` with `idempotencyKey` + `userIds: [2,6,11,5]`:
  per-item `success` / `skipped:auto_assigned` / `skipped:not_assigned` / `failed:not_in_scope`;
  counts 1/2/1, `seatsUsed` 7→6, one batch id, one audit row per requested item.
  The same key replays byte-identical result and does not mutate rows or add audit rows.
  Released member 2 detail retains `firstSource=direct` and a `revoked` history row.
- `POST /team/seat_policies/{policyId}/delete`:
  - releasing the dept-east AUTO policy → `releasedCount=1`, `retainedCount=0`,
    `convertedToDirectCount=0`, seatsUsed 6→5;
  - keeping the dept-sales LOGIN policy (two supported grants: user 7 seeded and user 10
    after recovery) → `releasedCount=0`, `retainedCount=2`, `convertedToDirectCount=2`,
    seatsUsed unchanged; the kept grant's `firstSource` stays `dept_login` while current
    `supportingSources=["direct"]` / `primarySource=direct`.
  - active policy count becomes 0.
- Availability gate: while the port reports unavailable, in-scope assign (user 8) and
  in-scope login (user 10, covered by the login policy) both fail 409
  `enterprise_service_unavailable` with `detail` naming `no_usable_token_bank_credits`;
  seat rows are unchanged and the port was called. After recovery, the same assign is 201
  and login is 200 (`firstSource=dept_login`), seatsUsed increases accordingly.
- Generated SDK leg (same router over TCP): `getSeatOverview`, filtered/paginated
  `listSeats`, `getSeatDetail`, `listSeatAudit` (incl. restricted 403), `bulkReleaseSeats`
  with `idempotencyKey` + replay (response has no `requestId`; `batchId` is stable),
  `deleteSeatPolicy('release'|'keep')` result counts, and the kept-seat source state.

## 4. Exact commands and results

Environment: fresh disposable PostgreSQL 16.4, data directory outside the repository,
`SDKWORK_DATABASE_TEST_POSTGRES_URL=postgresql://postgres@127.0.0.1:55471/postgres`.
The schema is created and dropped by each test; the instance was stopped after verification.

```text
cargo test -p sdkwork-routes-membership-app-api --offline
```
- lib: `8 passed; 0 failed`; new test target 2 ignored; existing live target 1 ignored;
  doc-tests 0.

```text
cargo test -p sdkwork-routes-membership-app-api \
  --test team_seat_http_e2e_live_postgres \
  --test team_seat_flows_http_e2e_live_postgres \
  --offline -- --ignored --nocapture --test-threads=1
```
- new target: `2 passed; 0 failed` (raw HTTP + generated-SDK test)
- existing target: `1 passed; 0 failed`
- generated-SDK vitest inside the new test: `Test Files 1 passed (1); Tests 3 passed (3)`
  (filtered list -> detail/audit; bulk release/replay/audit/policy disposition; order
  shrink request shape against live stub)
- generated-SDK vitest inside the existing test: `Tests 3 passed (3)`
- exit status from the test runner: all targets `test result: ok`.

Enterprise-admin (from `apps/sdkwork-enterprise-admin-pc/packages/sdkwork-enterprise-admin-pc-admin-subscription`):

```text
node --test tests/*.test.mjs
```
- `tests 33; pass 33; fail 0` (includes service coverage for the new ops and
  `requestId` removal from the bulk result).

```text
node node_modules/vitest/vitest.mjs run
```
- `Test Files 1 failed | 2 passed (3); Tests 5 failed | 35 passed (40)`.
- all 5 failures are the pre-existing `TeamSubscriptionPage` shared team-surface cases
  failing inside `sdkwork-membership-pc-subscription` with
  `TypeError: Cannot read properties of null (reading 'useMemo')` (React hook resolution
  through a federated sibling source). They are the same five failures recorded by the
  prior round and do not involve the files added here.

```text
node D:/sdkwork-space/sdkwork-specs/tools/typecheck-strict.mjs \
  --root apps/sdkwork-enterprise-admin-pc/packages/sdkwork-enterprise-admin-pc-admin-subscription --scope own
```
- command exit 1: `1 project(s), own=8, external=121, scope=own`.
- own errors are the pre-existing `exactOptionalPropertyTypes` mismatches in
  `SubscriptionCommerceDialogs.tsx`, `TeamSurfaceCheckoutModal.tsx`, `TeamSeatsPage.tsx`,
  `TeamSubscriptionPage.tsx` and the unused `input` in
  `tests/teamSubscriptionPages.ui.test.tsx`. The added live test/config is not in the
  error list.

```text
node D:/sdkwork-space/sdkwork-specs/tools/typecheck-strict.mjs \
  --root apps/sdkwork-enterprise-admin-pc --scope own
```
- command exit 1: `25 project(s), own=16, external=453, scope=own`; the app-root run adds
  its pre-existing project errors (e.g. `enterpriseAdminRuntime.ts` agent service typing);
  none are attributed to this change.

The package `typecheck` script itself (`pnpm --dir ... typecheck`) fails before invoking the
tool: its relative path `../../../../sdkwork-specs/tools/typecheck-strict.mjs` resolves to
`D:\sdkwork-space\sdkwork-enterprise-admin\sdkwork-specs\...` (missing). The authoritative
tool was therefore run directly as above; the script-path defect is pre-existing.

## 5. Remaining gaps

- The account-owned availability read is substituted by a fake decision port. The real
  `AccountEnterpriseServiceAvailability` / `PostgresBillingPolicyStore` path is not exercised
  through HTTP here (it has its own repository live test).
- JWT signing/issuance and IAM session login are still not exercised (test principal
  resolver substitution only); no browser E2E.
- Order shrink is covered only at the generated-SDK request-shape level against a live stub
  order server. No real order app router/repository, paid-order evidence, PSP sandbox,
  membership shrink commit or refund settlement is exercised. That remains a separate
  live order E2E gap.
- This round covers the app API; the backend-admin seat endpoints were not exercised.
- The five pre-existing UI test failures and the pre-existing TypeScript errors above are
  unchanged; the workspace-wide suite was not run.
- Live tests carry `#[ignore]` and need a local PostgreSQL URL; they are not part of the
  default test command.
