# REVIEW-20261218: commercial team seats — source claims, department policies and blacklist

- Status: implemented and verified on a disposable PostgreSQL database (migration 0015).
- Scope: commercial team seats owned by `sdkwork-membership` only. IAM application
  enterprise seats (`iam_application_enterprise_*`) are a separate product and are
  never read or written by this change.
- IAM changes are read-port only: the organization directory gains a department
  tree and active department-member projections; existing active-member reads now
  exclude disabled/deleted IAM users. No IAM callback/outbox is wired.

## Schema (migration 0015)

| Table | Purpose |
| --- | --- |
| `membership_seat_source_claim` | One supporting source for one occupied grant. `state` is `active`, `released` (explicit single release) or `revoked` (source/system loss). A unique active index is `(tenant_id, subscription_id, assignment_id, source_type, COALESCE(policy_id, ''))`; one DIRECT claim per grant, one claim per (grant, policy). Claims never count as seats. |
| `membership_seat_policy` | Department allocation policy bound to `(tenant, organization, subscription, department)`, with `allocation_type` `auto` or `login`. Active uniqueness is `(tenant, subscription, department, allocation_type)`; deleted rows remain history. |
| `membership_seat_blacklist` | Per-subscription member blacklist; `state` is `active` or `removed`. Active uniqueness is `(tenant, subscription, user)`. |

The occupied grant remains `membership_seat_assignment` (ACTIVE + SUSPENDED from
0014) and its partial unique indexes are unchanged: one occupied grant per
(subscription, user) and per (subscription, seat_no). `seats_used` is recounted
from that ledger.

`seat_policy_create`, `seat_policy_update`, `seat_policy_delete`,
`seat_blacklist_add`, `seat_blacklist_remove`, `seat_claim` and `seat_login` were
added to the `membership_change_log` action check. Policy, blacklist, claim and
login writes carry operator, subject, before/after metadata, result counts and an
audit row.

### Explicit backfill

The ONLY rows inserted by 0015 are one `direct` active claim for each existing
`active`/`suspended` `membership_seat_assignment` (id `assignmentId:direct`, created
from `assigned_at`). Revoked grants are untouched and no `dept_auto`/`dept_login`
claim is invented because no legacy department policies existed.

### Migration contract registry

`database/contract/schema.yaml`, `table-registry.json` and
`database/database.manifest.json` were updated (contract version 1.5.0) with the
three new tables.

## Semantics

- **One seat, many sources.** An occupied grant can be supported by several
  active claims (e.g. DIRECT + DEPT_AUTO + DEPT_LOGIN); they all point at the same
  single grant. Team seat list/detail projections expose `supportingSources`
  (display priority DIRECT > DEPT_AUTO > DEPT_LOGIN > EXTERNAL, distinct),
  `supportingCount` and `primarySource`.
- **Direct assign** on an existing grant (active or suspended) only asserts a
  DIRECT claim. It never occupies another seat and never resurrects a suspended
  grant. A repeat is idempotent. The capacity check for a new grant is still
  `seats_used < seats_purchased` under the per-subscription advisory lock; legacy
  `flex_overflow` still grants no overflow.
- **Department AUTO policy** creation immediately evaluates its own and every
  existing AUTO policy. Covered eligible members receive DEPT_AUTO claims; a
  member with an occupied grant only gains a claim, otherwise the lowest free seat
  is used while capacity remains. Members that cannot be seated remain visible in
  the read-only unmet list (`capacity_exhausted`).
- **Department LOGIN policy** creation creates no claim and no grant. Only the
  explicit `teamSeats.login` trigger (or the owning store method used by a later
  CloudRouter/adapter) creates DEPT_LOGIN claims. It refuses an expired/suspended
  subscription, a blacklisted member, or exhausted capacity, and returns the
  existing occupied grant without a second seat/claim. A release marks the LOGIN
  claim `released` while the policy remains; a later trigger can occupy again.
- **Parent/child hierarchy.** An active ancestor with the same allocation type
  blocks creating a descendant policy; a child-first policy does not block its
  later ancestor; a different allocation type may coexist (including on the same
  department). The check uses the IAM department closure projection and never an
  IAM table read from membership.
- **Deterministic allocation order (stable across retries).**
  1. Policies: department depth DESC (deepest first), `created_at` ASC, policy id.
  2. Covered candidates: deepest matching department first (ties: department id
     ASC), then IAM assignment `effective_from` (joined_at, unknown last), then
     user id ASC.
  3. A member already holding an occupied grant only gains a claim; only a member
     without a grant consumes free capacity, in this order.
  4. A member covered by several departments/policies receives one claim per
     policy, all on the same grant.
- **Single release.** Any active DEPT_AUTO claim blocks the release. Otherwise
  DIRECT claims are released first and only DIRECT is removed: if another active
  claim (for example DEPT_LOGIN) remains, the grant stays occupied. With no
  DIRECT claim, a LOGIN claim is released and, when it was the final source, the
  grant is revoked as `manual`. An EXTERNAL-only grant refuses single release.
  The existing owner-last-seat guard applies only when the grant is actually
  closed. `seats_used` is recounted from the ledger.
- **Policy deletion.** `keep_assigned=false` closes this policy's claims and
  revokes only grants losing their final support. `keep_assigned=true` inserts a
  DIRECT claim only on an occupied grant that would lose its final support, then
  closes this policy's claims — other claims are untouched and unallocated members
  are never converted. Counts and the audit row are returned by the store (the
  HTTP DELETE operations are standard 204 commands).
- **Blacklist.** Adding a member immediately revokes all their occupied
  (active/suspended) grants in that pool and closes all their active claims (any
  source) in the same transaction. New DIRECT/API-style/dept/LOGIN allocation is
  refused (`seat_blacklisted`). Removing the entry re-evaluates AUTO only:
  covered members can receive an AUTO grant immediately; LOGIN waits for its next
  trigger; a released DIRECT claim is never restored.
- **IAM snapshot reconciliation.** `teamSeats.reconcile` (app: team-scoped;
  backend: explicit organization) authorizes through IAM and, in one transaction
  under the per-subscription advisory lock, validates every active claim against
  the IAM snapshot (active user/membership, applicable department coverage,
  active policy), closes invalid claims with a reason, revokes grants with no
  remaining source, then evaluates every AUTO policy under capacity. `seats_used`
  is recounted. A repeat call writes no grant/claim and reports `revokedCount=0`.
  Leaving only a department removes the dept claims but keeps any other source
  (e.g. DIRECT); deactivation/removal closes claims and releases the grant.
- **Suspension/renewal.** Expiry still just moves ACTIVE grants to SUSPENDED and
  keeps their claims. Renewal revalidation still restores only existing suspended
  grants; invalid rows are closed together with their active claims (revoked
  history). No policy or login allocation consumes PENDING/new capacity there.

## IAM directory port (read-only extension, IAM repo)

`IamOrganizationDirectory` gains two defaulted methods so unrelated fakes keep
compiling:

- `list_organization_departments(tenant_id, organization_id)` →
  `IamOrganizationDepartmentRecord { department_id, parent_department_id, name,
  status, depth, ancestor_department_ids }` (nearest-first ancestors, ordered
  depth ASC then id).
- `list_active_department_members(tenant_id, organization_id, department_id,
  include_descendants)` → `IamDepartmentMemberRecord { department_id (the
  member's assigned department), user_id, membership_id, display_name, joined_at,
  depth (relative to the queried department) }`, ordered user, depth DESC,
  department. Active IAM organization membership, active department, active user
  (not disabled/deleted), and the effective-from/effective-to window are applied.

Existing active-member reads used by membership (`count_active_members`,
`list_active_members`, `count_active_members_matching`, `load_active_member`,
`filter_active_member_ids`) now also require the IAM user to be active and not
deleted. `iam_*` tables are still never named by membership SQL.

## APIs (owning OpenAPI authorities, generated SDKs)

App (`/app/v3/api/memberships`):

- `GET/POST /team/seat_policies` → `teamSeatPolicies.list` / `.create`
- `PATCH/DELETE /team/seat_policies/{policyId}` → `.update` / `.delete`
- `GET /team/seat_policies/unmet` → `teamSeatUnmetCandidates.list`
- `GET/POST /team/seat_blacklist`, `DELETE /team/seat_blacklist/{userId}` →
  `teamSeatBlacklist.list` / `.create` / `.delete`
- `POST /team/seats/login` → `teamSeats.login`
- `GET /team/seats` now returns the effective sources.

Backend (`/backend/v3/api/memberships`):

- `GET/POST /team_seat_policies`, `PATCH/DELETE /team_seat_policies/{policyId}`,
  `GET /team_seat_policies/unmet`
- `GET/POST /team_seat_blacklist`, `DELETE /team_seat_blacklist/{userId}`
- `POST /team_seats/login`, and `GET /team_seats` returns the effective sources.

All writes are authorized with the existing IAM capability
`membership.team.seat.manage` (membership resolves it through the directory port)
and the server-resolved tenant/organization scope. Backend read/write operations
carry `commerce.memberships.read` / `.write`. DELETE operations are canonical 204
without JSON bodies; counts are still available from the owning store methods and
are written to the audit log.

OpenAPI rule notes: path segments are lower_snake_case; operationIds use the
canonical action (`list` for unmet candidates); int64 counts on the backend are
decimal strings (`x-sdkwork-int64-string`), app seat/count fields follow the
existing app numeric contract. `pnpm sdk:openapi:materialize` + both canonical
`generate-sdk.mjs` commands produced the app/backend SDK changes; generated files
were not hand-edited.

## Verification (exact commands, disposable local PostgreSQL)

All commands were run from `D:/sdkwork-space/sdkwork-membership` unless noted.

| Command | Result |
| --- | --- |
| `cargo test -p sdkwork-membership-repository-sqlx --lib --offline` | 41 passed, 0 failed (includes 6 new pure model tests) |
| `cargo test -p sdkwork-membership-repository-sqlx --test membership_sqlx_standard --offline` | 23 passed, 0 failed (includes 3 new static contract tests) |
| `cargo test -p sdkwork-membership-repository-sqlx --test team_seat_claims_live_postgres --offline -- --ignored --test-threads=1` | 6 passed, 0 failed (new live tests: AUTO determinism/unmet, LOGIN trigger/release, mixed sources/blacklist, hierarchy/delete keep/release, deactivate/leave/remove reconcile, release final support) |
| `cargo test -p sdkwork-membership-repository-sqlx --test team_seats_live_postgres --offline -- --ignored --test-threads=1` | 4 passed |
| `cargo test -p sdkwork-membership-repository-sqlx --test admin_team_seats_live_postgres --offline -- --ignored --test-threads=1` | 7 passed |
| `cargo test -p sdkwork-membership-repository-sqlx --test admin_team_subscription_grant_live_postgres --offline -- --ignored --test-threads=1` | 3 passed |
| `cargo test -p sdkwork-membership-repository-sqlx --test team_seat_renewal_live_postgres --offline -- --ignored --test-threads=1` | 5 passed |
| `cargo test -p sdkwork-membership-repository-sqlx --test default_list_order_live_postgres --offline -- --ignored --test-threads=1` (with `SDKWORK_DATABASE_TEST_POSTGRES_URL`) | 2 passed |
| `cargo test -p sdkwork-membership-repository-sqlx --test membership_coupon_subscription_revoke_live_postgres --offline -- --ignored --test-threads=1` (with DB URL) | 6 passed |
| `cargo test -p sdkwork-membership-repository-sqlx --test membership_purchase_refund_live_postgres --offline -- --ignored --test-threads=1` (with DB URL) | 5 passed |
| `cargo test -p sdkwork-routes-membership-app-api --lib --offline` | 8 passed |
| `cargo test -p sdkwork-routes-membership-backend-api --lib --offline` | 8 passed |
| `cargo check --workspace --offline` | Finished successfully |
| `cargo check -p sdkwork-iam-directory-repository-sqlx --tests --offline` (in `sdkwork-iam`) | OK |
| `cargo test -p sdkwork-iam-directory-repository-sqlx --test organization_directory_standard --offline` (in IAM) | 13 passed, 1 ignored |
| `node scripts/materialize-membership-sdk-openapi.mjs` | app 37 ops; backend 36 ops |
| `node sdks/sdkwork-membership-app-sdk/bin/generate-sdk.mjs` / backend | generated successfully (app created 23/updated 5 models; backend updated 2 files) |
| `node custom/build-runtime.mjs` in both generated `server-openapi` dirs | exit 0, dist emitted |
| `node ../sdkwork-specs/tools/check-api-response-envelope.mjs --workspace .` | passed |
| `node ../sdkwork-specs/tools/check-tenant-isolation-sql.mjs --root .` | passed |
| `node ../sdkwork-specs/tools/check-api-operation-patterns.mjs --workspace .` | new operations have no violations; remaining violations are pre-existing `visibleOnStorefront` query-name findings on the catalog GETs (outside this change) |
| `rustfmt --edition 2021 --check` on touched/new Rust files | clean after formatting those specific files only |

Live-test prerequisite: local `sdkwork_ai_dev` PostgreSQL (or
`SDKWORK_DATABASE_TEST_POSTGRES_URL`). Each test creates a unique schema, applies
the baseline and migrations 0004, 0005, 0014, 0015, and does not touch existing
data. The new live test file is
`crates/sdkwork-membership-repository-sqlx/tests/team_seat_claims_live_postgres.rs`.

`publish-core.mjs --action check/build` could not complete in this environment:
its `npm install` rejects the generator-owned `workspace:*` dependency on
`@sdkwork/sdk-common` (`EUNSUPPORTEDPROTOCOL`). The canonical runtime build
(`node custom/build-runtime.mjs`) succeeded for both SDKs.

## Unfinished / remaining hooks (explicit)

- No continuous IAM → membership event delivery or outbox/callback is wired.
  IAM member add/remove/deactivate, department assignment changes and department
  moves/deletes take effect on the next synchronous `teamSeats.reconcile` (or
  another trigger: policy create/update, direct assign/release, blacklist
  add/remove, login trigger). This is deterministic and idempotent, but not a
  real-time event guarantee.
- `teamSeats.login` is an app/backend endpoint plus the owning store method; the
  CloudRouter login/admission path is not modified in this slice. A future
  adapter must call that trigger (or the store method) for DEPT_LOGIN behaviour.
- The app DELETE policy/blacklist and backend DELETE endpoints return 204 per the
  API operation pattern standard; detailed released/retained/converted counts are
  available from the store return values and audit metadata, not the HTTP body.
- Scope remains claims/policies/blacklist; no role/department management APIs,
  exports, proration, Credits, UI, or IAM application enterprise-seat changes
  were made.
- Pre-existing repository-workspace test compile failures in unrelated test
  targets (`update_plan_repro`, `admin_angel_plan_live_postgres`:
  missing `visible_on_storefront` initializer fields) were not modified. The
  touched crates and all team-seat live targets compile and pass.
- One unrelated untracked IAM file
  `crates/sdkwork-iam-context-service/src/management_scope.rs` failed to compile
  (`BTreeSet::append` with a Vec); it was minimally repaired (`extend`) so the
  membership dependency graph could be checked. This is outside the seat scope
  and should be reviewed by the IAM owner.
