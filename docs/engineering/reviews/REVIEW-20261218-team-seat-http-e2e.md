# REVIEW-20261218: restricted / export-only team-seat HTTP and generated-SDK live evidence

Status: verified; closes the API-level "HTTP to generated SDK" live evidence gap for
restricted and export-only commercial team-seat users.
Owner: `sdkwork-membership` (app HTTP route, seat store, IAM scope), with
`sdkwork-enterprise-admin` (generated membership app SDK + team-seat service).
Date: 2026-12-18
Task: `tree-653cf2ab1f27f981` / `seat-e2e-regression`
Related: `sdkwork-enterprise-admin/docs/engineering/reviews/REVIEW-20261218-workbuddy-seat-alignment.md`,
`REVIEW-20261218-team-seat-claims-policy.md`.

## 1. Scope

This round adds only tests and the narrow transport fix in section 5. It does not change the
seat authorization policy, API contract, SDK generated output, or database schema.

Files added/edited:

- `crates/sdkwork-routes-membership-app-api/tests/team_seat_http_e2e_live_postgres.rs` (new,
  ignored live test)
- `crates/sdkwork-routes-membership-app-api/Cargo.toml` (dev-only `async-trait`, `tower`)
- `apps/sdkwork-enterprise-admin-pc/packages/sdkwork-enterprise-admin-pc-admin-subscription/tests/teamSeatsSdkLiveHttp.live.test.ts` (new)
- `apps/sdkwork-enterprise-admin-pc/packages/sdkwork-enterprise-admin-pc-admin-subscription/vitest.live.config.ts` (new; explicit live-test config so the regular UI config is unchanged)
- `sdkwork-web-framework/crates/sdkwork-web-core/src/client_context_guard.rs` (narrow team-seat
  target-field exemption; see section 5)

## 2. What is real in the run

| Layer | Reality |
| --- | --- |
| PostgreSQL | Real local PostgreSQL 16.4, one disposable schema per run, created and `DROP ... CASCADE`d by the test. Membership baseline + migrations 0004, 0005, 0014-0020; IAM tables have the columns selected by the real adapter. PG was stopped after verification. |
| HTTP route | Real axum membership app router (`app_membership_router_with_postgres_pool`) behind the real `with_web_request_context(WebFrameworkLayer)` with the generated app route manifest, `ManifestAuthorizationPolicy`, request-context extraction and JSON body context guard. |
| Credentials | Real `Authorization: Bearer <auth_token>` plus `Access-Token: <access_token>` headers. Anonymous and mismatched-pair requests are rejected 401 by the framework. |
| Authorization | Real `PostgresCommerceMembershipStore` and real `SqlxIamOrganizationDirectory` querying seeded IAM tenant/user/organization/role/permission/binding/department rows. Role, permission and management scope are resolved from the database on every request; there is no scope cache. |
| Generated SDK | Real `@sdkwork/membership-app-sdk` `createClient` (current TypeScript source), real `createEnterpriseAdminTeamSubscriptionService`, executed by Vitest in a separate process against the same router served over a real `127.0.0.1` TCP listener. No fake SDK, no raw `fetch`, no manually built auth headers. |
| Browser | Not used. This is HTTP API-level evidence, not browser E2E. |

Substitution: JWT signature verification/issuance is replaced by `TestPrincipalResolver`, which
maps fixed `test-auth-*` / `test-access-*` token pairs to the canonical production-shaped
`WebRequestPrincipal` (tenant `100001`, organization `999999901`, `ORGANIZATION` login scope,
actor user id). It does not decide permissions or scope, does not bypass the tenant/organization
checks, and is test-only. The production IAM resolver still owns real credential verification.
The `WebFrameworkLayer` is built with the framework's test-default surrounding security policy
(CORS/rate limits); the standard authentication, JSON body-guard, route manifest,
`ManifestAuthorizationPolicy`, handler, store and IAM paths are the real ones.

## 3. Disposable fixture

- Tenant `100001`, organization `999999901`, bound subscription `sub-http-e2e` with 5 seats.
- Occupied: user `2` active in `dept-sales` (in scope), user `4` suspended in `dept-sales` +
  `dept-support` (in scope; export must show only the in-scope `Sales` department), user `5`
  active in `dept-support` (out of scope). `dept-east` is a child of `dept-sales`.
- Blacklist seed: user `8` (in scope), user `9` (out of scope).
- `custom_team_seat_restricted`: `commerce.memberships.seats.read` + `.manage`, user binding
  scope `department` / `dept-sales` / `department_and_children`.
- `custom_team_seat_export_only`: only `commerce.memberships.seats.export`, same department
  binding.
- `custom_membership_reader_with_app_orders`: `commerce.memberships.read`,
  `iam.enterprise_orders.read`, `iam.enterprise_orders.manage`, `iam.enterprise_seats.export`,
  `iam.organizations.read`, `iam.memberships.read`, organization binding.
- Control: standard `org_team_seat_admin` with read+manage+export at organization scope.

## 4. Verified behaviours

Restricted read+manage role (department scope):

- HTTP `GET /team/seats/overview` returns `managementScope=departments`,
  `inScopeSeatsUsed=2`, `organizationSeatsAvailable=2`, `canManagePolicies=false`,
  `canExport=false`.
- `GET /team/seats?page_size=1` returns one row and `pageInfo.totalItems="2"` on both page 1 and
  page 2; only user `2` and user `4` are ever returned. The total is scope-filtered before
  pagination.
- Policy list, unmet candidates, policy create, seat-policy update, reconcile, allocate,
  subscription read, bind and export return HTTP 403 `seat_management_forbidden`.
- In-scope assign (`POST /team/seats`, user `6`) is 201 and raises the in-scope total to 3;
  release (`DELETE /team/seats/6`) is 204 and returns the total to 2.
- Out-of-scope assign/release target and nonexistent target produce identical HTTP status and
  Problem+json business fields (correlation/routing removed before comparison).
- Scoped blacklist is kept by design: list shows only in-scope user `8`, never out-of-scope user
  `9`; add user `7` (201) then remove (204) works; deleting out-of-scope user `9` returns 204 as
  an idempotent no-op and leaves its blacklist row active.

Export-only role:

- `POST /team/seats/export` is 200 with server CSV: `rowCount=2`, `truncated=false`,
  `fileName=team-seats.csv`; CSV contains `Member 2`, `Member 4`, `one-2`, `one-4` and
  `"Sales"`, and contains neither `Member 5`/`Member 3` nor `Support`.
- The `membership_change_log` audit row has `action=seat_export`, operator `202`,
  `metadata.scopeKind=departments`, `metadata.rowCount=2`, `metadata.truncated=false`.
- Overview, list, policy list, blacklist list, assign, release, policy update, reconcile and
  allocate all return 403.

Role/binding removal and stale grants:

- Setting the restricted binding inactive makes the very next HTTP request 403; seat rows are
  byte-identical before/after (checked via an ordered id/user/state snapshot). Restoring the
  binding returns 200 on the next request.
- Disabling the restricted role makes the next request 403, again without changing seat rows.
- Deactivating the export binding makes the next export 403 and writes a `seat_export_failed`
  audit with `failureReason=permission_denied`; restoring it makes the next export 200.

Ordinary permissions:

- The `commerce.memberships.read` + IAM application-order role receives 403
  `seat_management_forbidden` for all 20 exercised team/seat routes (overview, list, assign,
  release, export, reconcile, allocate, policy update, login, policy list/create/unmet/update/
  delete, blacklist list/add/delete, subscription read/bind/shrink). No seat row is mutated.
- Control: the organization-scoped standard `org_team_seat_admin` still gets 200 overview with
  `managementScope=all_organization` and `inScopeSeatsUsed=3`, so the denials are authorization.

Generated SDK (enterprise-admin, same live router):

- `createClient({ baseUrl, authToken, accessToken })` + `createEnterpriseAdminTeamSubscriptionService`.
- Restricted: overview/list pagination, policy/unmet/export denials, in-scope assign/release, and
  total 2 -> 3 -> 2.
- Export-only: scoped CSV (2 rows, metadata, in-scope-only content) and read/write denials.
- Ordinary role: overview/list/subscription/export/assign/release/policy/reconcile/allocate/login/
  unmet/blacklist denials through the generated client.

## 5. Discovered transport bug and fix

The generated SDK exposed a real HTTP-only failure that the first direct-router test missed:

- Real HTTP clients send `Content-Length`. The framework's JSON body context-selector guard then
  inspected the app-api bodies and rejected:
  - `{"userId": ...}` on `POST /app/v3/api/memberships/team/seats`,
    `/team/seats/login`, `/team/seat_blacklist` with HTTP 400
    `client must not supply context selector body field userId`;
  - `{"organizationId": ...}` on `POST /app/v3/api/memberships/team/subscription/bind`.
- These fields are legitimate **target resource identifiers** (the store authorizes the target
  member/organization against the caller's live IAM management scope; organization/tenant
  selection still comes from the verified credential), matching API_SPEC section 10's target-id rule.
  The guard's heuristic was too broad for these existing seat contracts.
- The direct Rust helper now also sends `Content-Length` so it exercises the same production
  guard as the generated SDK.

Fix in `sdkwork-web-framework/crates/sdkwork-web-core/src/client_context_guard.rs`: explicit
path+key exemptions, no wildcard:

- `userId` only on the three team-seat command paths above;
- `organizationId` only on the bind path;
- all other context selectors (`tenantId`, `organizationId`, `sessionId`, etc.) remain rejected
  on those paths, `userId` remains rejected elsewhere, and the login-context `organizationId`
  exemption is unchanged.

Unit tests added in the same module cover allowed targets, rejected tenant/organization/session
selectors on those paths, and rejection outside the declared commands.

## 6. Commands and results

Environment: a fresh disposable PostgreSQL instance on `127.0.0.1:55461` (trust auth, private
data dir outside the repository), `SDKWORK_DATABASE_TEST_POSTGRES_URL` pointing at it.

```text
cargo test -p sdkwork-routes-membership-app-api \
  --test team_seat_http_e2e_live_postgres --offline -- --ignored --nocapture --test-threads=1
```

- Result: `1 passed; 0 failed` (4.56s). This one test creates/seeds a disposable schema, drives
  the real router, then starts a real local TCP listener and runs the enterprise-admin live
  Vitest leg against it.
- Generated SDK leg inside it: `Test Files 1 passed (1); Tests 3 passed (3)`.
- Membership crate regression: `cargo test -p sdkwork-routes-membership-app-api --offline` ->
  8 lib tests passed; the new live test is 1 ignored; doc-tests 0.
- Framework guard regression: `cargo test -p sdkwork-web-core --lib client_context_guard --offline`
  -> 15 passed; full `cargo test -p sdkwork-web-core --lib --offline` -> 268 passed.
- Enterprise-admin unit (`node --test tests/*.test.mjs`) -> 22 passed.
- Enterprise-admin regular `vitest run` is unchanged and excludes this live file: 19 passed, 5
  pre-existing `TeamSubscriptionPage` UI failures are present in the dirty tree and do not
  involve the files added here.
- Package strict typecheck reports existing errors in other dirty files (`SubscriptionCommerceDialogs.tsx`,
  `TeamSurfaceCheckoutModal.tsx`, `TeamSeatsPage.tsx`, `TeamSubscriptionPage.tsx`); it reports
  no error from the new live test/config.

The successful run dropped its schema and the disposable PostgreSQL instance was stopped.

## 7. Remaining limits

- No JWT signing/issuance or IAM session login was exercised; credential verification alone is
  the documented test-only resolver substitution. Everything after credential resolution is the
  production route/store/IAM SQL path.
- No browser E2E was run.
- `truncated=true` (more than 10,000 in-scope rows) was not forced; this run asserts the truncation
  metadata/audit fields (`truncated=false`, `rowCount=2`, `scopeKind=departments`) are present and
  recorded. The deterministic `TEAM_SEAT_EXPORT_ROW_LIMIT + 1` query remains pinned by the
  existing seat source/live tests.
