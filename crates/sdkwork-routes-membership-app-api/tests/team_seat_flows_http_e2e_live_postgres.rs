//! Live HTTP end-to-end proof for the newer commercial team-seat operations.
//!
//! Covered through the real membership app HTTP stack:
//! - `GET /team/seats` `q` / `source` / `state` filters, scoped totals and
//!   masked IAM identity projection (`firstSource`, names, OneID, email, phone);
//! - `GET /team/seats/{userId}` detail/history (assignment, source claims,
//!   change log) inside the caller's management scope;
//! - `GET /team/seats/audit` full-organization audit list with pagination;
//! - `POST /team/seats/bulk_release` per-item success/skipped/failed outcomes
//!   and idempotent replay by `idempotencyKey` (the returned batch id is stable);
//! - `POST /team/seat_policies/{policyId}/delete` disposition counts;
//! - `GET /team/seats/overview` subscription/availability read state;
//! - the account-owned service-availability gate refusing new occupancy and
//!   allowing it again after recovery.
//!
//! Only credential signature verification is substituted: `TestPrincipalResolver`
//! maps fixed test token pairs to the canonical `WebRequestPrincipal`. The
//! IAM directory adapter reads real seeded PostgreSQL rows, the store is the
//! production `PostgresCommerceMembershipStore`, and the availability port is
//! a test double toggled between available/unavailable. Everything after
//! credential resolution and the account-owned availability decision is the
//! production route/store/IAM SQL path.
//!
//! Run with a disposable PostgreSQL schema:
//!
//! ```text
//! cargo test -p sdkwork-routes-membership-app-api \
//!   --test team_seat_flows_http_e2e_live_postgres --offline -- \
//!   --ignored --nocapture --test-threads=1
//! ```

use std::str::FromStr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

use async_trait::async_trait;
use axum::body::{to_bytes, Body};
use axum::http::{header, Method, Request, StatusCode};
use axum::Router;
use sdkwork_membership_repository_sqlx::{
    EnterpriseServiceAvailability, EnterpriseServiceAvailabilityFuture,
    EnterpriseServiceAvailabilityPort, EnterpriseServiceAvailabilityQuery,
    PostgresCommerceMembershipStore, SnowflakeMembershipEntityIdGenerator,
};
use sdkwork_routes_membership_app_api::{
    app_membership_router_with_store, APP_API_HTTP_ROUTE_MANIFEST,
};
use sdkwork_web_axum::{with_web_request_context, WebFrameworkLayer};
use sdkwork_web_core::{
    ManifestAuthorizationPolicy, WebAuthLevel, WebDeploymentMode, WebEnvironment,
    WebFrameworkError, WebLoginScope, WebRequestContextResolver, WebRequestPrincipal,
    WebSubjectType,
};
use serde_json::{json, Value};
use sqlx::postgres::PgConnectOptions;
use sqlx::{postgres::PgPoolOptions, PgPool};
use tower::ServiceExt;

static SCHEMA_SEQUENCE: AtomicU64 = AtomicU64::new(0);

const TENANT: &str = "100001";
const ORGANIZATION: &str = "999999901";
const RESTRICTED_ACTOR: &str = "201";
const BASIC_ACTOR: &str = "203";
const FULL_ACTOR: &str = "204";

const AUTH_RESTRICTED: &str = "test-auth-flow-restricted";
const ACCESS_RESTRICTED: &str = "test-access-flow-restricted";
const AUTH_BASIC: &str = "test-auth-flow-basic";
const ACCESS_BASIC: &str = "test-access-flow-basic";
const AUTH_FULL: &str = "test-auth-flow-full";
const ACCESS_FULL: &str = "test-access-flow-full";

const SEATS_PATH: &str = "/app/v3/api/memberships/team/seats";
const POLICIES_PATH: &str = "/app/v3/api/memberships/team/seat_policies";

fn database_url() -> String {
    std::env::var("SDKWORK_DATABASE_TEST_POSTGRES_URL")
        .or_else(|_| std::env::var("SDKWORK_DATABASE_URL"))
        .unwrap_or_else(|_| {
            "postgresql://sdkwork_ai_dev:sdkworkdev123@127.0.0.1:5432/sdkwork_ai_dev".to_owned()
        })
}

/// Test-only credential resolver: only signature verification is substituted.
#[derive(Clone, Default)]
struct TestPrincipalResolver;

fn principal_for(actor_user_id: &str) -> WebRequestPrincipal {
    WebRequestPrincipal::builder()
        .tenant_id(TENANT)
        .organization_id(Some(ORGANIZATION.to_owned()))
        .login_scope(WebLoginScope::Organization)
        .user_id(actor_user_id)
        .session_id(Some(format!("test-session-{actor_user_id}")))
        .app_id("sdkwork-membership")
        .environment(WebEnvironment::Test)
        .deployment_mode(WebDeploymentMode::Local)
        .auth_level(WebAuthLevel::Password)
        .subject_type(WebSubjectType::User)
        .build()
}

fn token_pairs() -> [(&'static str, &'static str, &'static str); 3] {
    [
        (AUTH_RESTRICTED, ACCESS_RESTRICTED, RESTRICTED_ACTOR),
        (AUTH_BASIC, ACCESS_BASIC, BASIC_ACTOR),
        (AUTH_FULL, ACCESS_FULL, FULL_ACTOR),
    ]
}

#[async_trait]
impl WebRequestContextResolver for TestPrincipalResolver {
    async fn resolve_api_key(
        &self,
        _raw_api_key: &str,
    ) -> Result<WebRequestPrincipal, WebFrameworkError> {
        Err(WebFrameworkError::missing_credentials(
            "api key credentials are not used by this test",
        ))
    }

    async fn resolve_dual_token(
        &self,
        raw_auth_token: &str,
        raw_access_token: &str,
    ) -> Result<WebRequestPrincipal, WebFrameworkError> {
        let Some((_, expected_access, actor)) = token_pairs()
            .into_iter()
            .find(|(auth, _, _)| *auth == raw_auth_token)
        else {
            return Err(
                WebFrameworkError::missing_credentials("unrecognized test auth token")
                    .with_reason("invalid-test-token"),
            );
        };
        if raw_access_token != expected_access {
            return Err(WebFrameworkError::missing_credentials(
                "test auth/access token pair mismatch",
            )
            .with_reason("invalid-test-token-pair"));
        }
        Ok(principal_for(actor))
    }

    async fn resolve_access_token(
        &self,
        _raw_access_token: &str,
    ) -> Result<WebRequestPrincipal, WebFrameworkError> {
        Err(WebFrameworkError::missing_credentials(
            "access-token-only resolution is not used by this test",
        ))
    }
}

/// Account-availability test double: every call is a real membership -> port
/// consultation; only the account-owned decision is substituted so both the
/// unavailable and recovered branches can be exercised deterministically.
#[derive(Debug)]
struct FakeServiceAvailability {
    available: AtomicBool,
    calls: AtomicU64,
}

impl FakeServiceAvailability {
    fn new(available: bool) -> Arc<Self> {
        Arc::new(Self {
            available: AtomicBool::new(available),
            calls: AtomicU64::new(0),
        })
    }

    fn set_available(&self, available: bool) {
        self.available.store(available, Ordering::SeqCst);
    }

    fn calls(&self) -> u64 {
        self.calls.load(Ordering::SeqCst)
    }
}

impl EnterpriseServiceAvailabilityPort for FakeServiceAvailability {
    fn check_team_service_availability<'a>(
        &'a self,
        _query: EnterpriseServiceAvailabilityQuery,
    ) -> EnterpriseServiceAvailabilityFuture<'a> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let available = self.available.load(Ordering::SeqCst);
        Box::pin(async move {
            if available {
                Ok(EnterpriseServiceAvailability::CreditsAvailable)
            } else {
                Ok(EnterpriseServiceAvailability::Unavailable {
                    reason: "no_usable_token_bank_credits".to_owned(),
                })
            }
        })
    }
}

fn test_router(pool: &PgPool, availability: Arc<FakeServiceAvailability>) -> Router {
    let store = PostgresCommerceMembershipStore::new(pool.clone())
        .with_enterprise_service_availability(availability);
    let router = app_membership_router_with_store(
        Arc::new(store),
        Arc::new(SnowflakeMembershipEntityIdGenerator::default()),
    );
    let layer = WebFrameworkLayer::new(TestPrincipalResolver)
        .with_route_manifest(APP_API_HTTP_ROUTE_MANIFEST.clone())
        .with_authorization_policy(Arc::new(ManifestAuthorizationPolicy::new(
            APP_API_HTTP_ROUTE_MANIFEST.clone(),
        )));
    with_web_request_context(router, layer)
}

#[derive(Debug)]
struct HttpResponse {
    status: StatusCode,
    content_type: String,
    body: Value,
}

fn auth_for(actor: &str) -> (&'static str, &'static str) {
    match actor {
        "restricted" => (AUTH_RESTRICTED, ACCESS_RESTRICTED),
        "basic" => (AUTH_BASIC, ACCESS_BASIC),
        "full" => (AUTH_FULL, ACCESS_FULL),
        other => panic!("unknown test actor {other}"),
    }
}

async fn send(
    app: &Router,
    method: Method,
    uri: &str,
    actor: Option<&str>,
    body: Option<Value>,
) -> HttpResponse {
    let mut builder = Request::builder().method(method.clone()).uri(uri);
    if let Some(actor) = actor {
        let (auth, access) = auth_for(actor);
        builder = builder
            .header(header::AUTHORIZATION, format!("Bearer {auth}"))
            .header("access-token", access);
    }
    let request_body = match body {
        Some(body) => {
            let serialized = body.to_string();
            builder = builder
                .header(header::CONTENT_TYPE, "application/json")
                // Real HTTP clients (including the generated SDK's fetch) send
                // Content-Length. The framework's JSON body context guard keys
                // off it, so include it here as the prior HTTP E2E does.
                .header(header::CONTENT_LENGTH, serialized.len().to_string());
            Body::from(serialized)
        }
        None => Body::empty(),
    };
    let request = builder.body(request_body).expect("build test request");
    let response = app
        .clone()
        .oneshot(request)
        .await
        .expect("the in-process router must answer");
    let status = response.status();
    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    let bytes = to_bytes(response.into_body(), 32 * 1024 * 1024)
        .await
        .expect("read response body");
    let text = String::from_utf8_lossy(&bytes);
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|_| {
            panic!(
                "expected JSON from {method} {uri} (HTTP {status}); content-type={content_type}; body={text}"
            )
        })
    };
    HttpResponse {
        status,
        content_type,
        body,
    }
}

fn assert_ok(response: &HttpResponse, context: &str) {
    assert_eq!(
        response.status,
        StatusCode::OK,
        "{context}: expected HTTP 200, got {} body={}",
        response.status,
        response.body
    );
    assert_eq!(
        response.body.pointer("/code"),
        Some(&json!(0)),
        "{context}: success envelope must carry code 0, body={}",
        response.body
    );
}

fn assert_created(response: &HttpResponse, context: &str) {
    assert_eq!(
        response.status,
        StatusCode::CREATED,
        "{context}: expected HTTP 201, got {} body={}",
        response.status,
        response.body
    );
    assert_eq!(response.body.pointer("/code"), Some(&json!(0)));
}

/// Remove per-request correlation/path fields before comparing two Problems.
fn comparable_problem(response: &HttpResponse) -> Value {
    let mut value = response.body.clone();
    if let Some(object) = value.as_object_mut() {
        for key in [
            "traceId",
            "requestId",
            "timestamp",
            "path",
            "method",
            "route",
            "routing",
            "instance",
        ] {
            object.remove(key);
        }
    }
    value
}

async fn isolated_database() -> (PgPool, PgPool, String) {
    let url = database_url();
    let sequence = SCHEMA_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let schema = format!(
        "membership_team_flows_e2e_{}_{}",
        std::process::id(),
        sequence
    );
    let admin = PgPool::connect(url.trim())
        .await
        .expect("connect to the test PostgreSQL server");
    sqlx::query(sqlx::AssertSqlSafe(format!("CREATE SCHEMA {schema}")))
        .execute(&admin)
        .await
        .expect("create the disposable schema");
    let options = PgConnectOptions::from_str(url.trim())
        .expect("parse the test database URL")
        .options([("search_path", schema.as_str())]);
    let pool = PgPoolOptions::new()
        .max_connections(8)
        .connect_with(options)
        .await
        .expect("connect the disposable schema");
    (admin, pool, schema)
}

async fn apply_membership_schema(pool: &PgPool) {
    sqlx::raw_sql(include_str!(
        "../../../database/ddl/baseline/postgres/0001_membership_baseline.sql"
    ))
    .execute(pool)
    .await
    .expect("apply the membership baseline");
    for migration in [
        include_str!("../../../database/migrations/postgres/0004_membership_team_seats.up.sql"),
        include_str!(
            "../../../database/migrations/postgres/0005_membership_team_organization_binding.up.sql"
        ),
        include_str!(
            "../../../database/migrations/postgres/0014_membership_team_seat_suspension.up.sql"
        ),
        include_str!(
            "../../../database/migrations/postgres/0015_membership_team_seat_claims.up.sql"
        ),
        include_str!(
            "../../../database/migrations/postgres/0016_membership_team_seat_export_audit.up.sql"
        ),
        include_str!("../../../database/migrations/postgres/0017_membership_team_term.up.sql"),
        include_str!(
            "../../../database/migrations/postgres/0018_membership_team_credit_issuance.up.sql"
        ),
        include_str!(
            "../../../database/migrations/postgres/0019_membership_team_seat_shrink.up.sql"
        ),
        include_str!(
            "../../../database/migrations/postgres/0021_membership_team_seat_first_source.up.sql"
        ),
        include_str!(
            "../../../database/migrations/postgres/0020_membership_team_seat_shrink_periods.up.sql"
        ),
        include_str!(
            "../../../database/migrations/postgres/0022_membership_bulk_release_idempotency_and_refund_credit_cap.up.sql"
        ),
    ] {
        sqlx::raw_sql(migration)
            .execute(pool)
            .await
            .expect("apply a membership team-seat migration");
    }
}

/// Minimal IAM-owned tables read by the production directory adapter for
/// management scope, member identity projection and department closure. The
/// column types match what `SqlxIamOrganizationDirectory` selects, including
/// `iam_user.phone` and the BIGINT closure depth.
async fn apply_iam_directory_schema(pool: &PgPool) {
    sqlx::raw_sql(
        r#"
        CREATE TABLE iam_tenant_member (tenant_id TEXT, user_id TEXT, status TEXT);
        CREATE TABLE iam_user (
            id TEXT PRIMARY KEY, tenant_id TEXT, username TEXT, display_name TEXT, email TEXT,
            phone TEXT, status TEXT, is_deleted INTEGER DEFAULT 0
        );
        CREATE TABLE iam_organization (id TEXT PRIMARY KEY, tenant_id TEXT, status TEXT);
        CREATE TABLE iam_organization_membership (
            id TEXT PRIMARY KEY, tenant_id TEXT, organization_id TEXT, user_id TEXT, status TEXT,
            is_primary INTEGER DEFAULT 0, display_name TEXT, membership_kind TEXT,
            joined_at TEXT
        );
        CREATE TABLE iam_department (
            id TEXT PRIMARY KEY, tenant_id TEXT, organization_id TEXT, parent_department_id TEXT,
            name TEXT, status TEXT
        );
        CREATE TABLE iam_department_closure (
            tenant_id TEXT, organization_id TEXT, ancestor_department_id TEXT,
            descendant_department_id TEXT, depth BIGINT
        );
        CREATE TABLE iam_department_assignment (
            id TEXT PRIMARY KEY, tenant_id TEXT, organization_id TEXT,
            organization_membership_id TEXT, user_id TEXT, department_id TEXT, status TEXT,
            effective_from TEXT, effective_to TEXT
        );
        CREATE TABLE iam_role (
            id TEXT PRIMARY KEY, tenant_id TEXT, organization_id TEXT, code TEXT, status TEXT,
            role_class TEXT, standard INTEGER
        );
        CREATE TABLE iam_permission (id TEXT PRIMARY KEY, code TEXT, status TEXT);
        CREATE TABLE iam_role_permission (
            tenant_id TEXT, role_id TEXT, permission_id TEXT
        );
        CREATE TABLE iam_role_binding (
            id TEXT PRIMARY KEY, tenant_id TEXT, organization_id TEXT, role_id TEXT,
            principal_kind TEXT, principal_id TEXT, scope_kind TEXT, scope_id TEXT,
            effect TEXT, data_scope_kind TEXT, effective_from TEXT, effective_to TEXT, status TEXT
        );
        CREATE TABLE iam_role_exclusion (
            tenant_id TEXT, role_id TEXT, excludes_role_id TEXT, status TEXT
        );
        CREATE TABLE iam_group (
            id TEXT PRIMARY KEY, tenant_id TEXT, organization_id TEXT, status TEXT
        );
        CREATE TABLE iam_group_member (
            tenant_id TEXT, group_id TEXT, principal_kind TEXT, principal_id TEXT, status TEXT
        );
        CREATE TABLE iam_user_identity (
            id TEXT PRIMARY KEY, tenant_id TEXT, user_id TEXT, provider TEXT, subject TEXT,
            created_at TEXT
        );
        "#,
    )
    .execute(pool)
    .await
    .expect("create the IAM directory tables read by the live adapter");

    sqlx::raw_sql(
        r#"
        INSERT INTO iam_tenant_member (tenant_id, user_id, status) VALUES
            ('100001', '201', 'active'),
            ('100001', '203', 'active'),
            ('100001', '204', 'active'),
            ('100001', '2', 'active'),
            ('100001', '3', 'active'),
            ('100001', '4', 'active'),
            ('100001', '5', 'active'),
            ('100001', '6', 'active'),
            ('100001', '7', 'active'),
            ('100001', '8', 'active'),
            ('100001', '9', 'active'),
            ('100001', '10', 'active'),
            ('100001', '11', 'active');
        INSERT INTO iam_user (id, tenant_id, username, display_name, email, phone, status, is_deleted) VALUES
            ('201', '100001', 'seat_restricted_actor', 'Restricted Actor', 'restricted@example.test', '13900000201', 'active', 0),
            ('203', '100001', 'membership_reader_actor', 'Membership Reader Actor', 'reader@example.test', '13900000203', 'active', 0),
            ('204', '100001', 'full_seat_admin_actor', 'Full Seat Admin Actor', 'full@example.test', '13900000204', 'active', 0),
            ('2', '100001', 'member2', 'Member 2', 'user2@example.com', '13800000002', 'active', 0),
            ('3', '100001', 'member3', 'Member 3', 'user3@example.com', '13800000003', 'active', 0),
            ('4', '100001', 'member4', 'Member 4', 'user4@example.com', '13800000004', 'active', 0),
            ('5', '100001', 'member5', 'Member 5', 'user5@example.com', '13800000005', 'active', 0),
            ('6', '100001', 'member6', 'Member 6', 'user6@example.com', '13800000006', 'active', 0),
            ('7', '100001', 'member7', 'Member 7', 'user7@example.com', '13800000007', 'active', 0),
            ('8', '100001', 'member8', 'Member 8', 'user8@example.com', '13800000008', 'active', 0),
            ('9', '100001', 'member9', 'Member 9', 'user9@example.com', '13800000009', 'active', 0),
            ('10', '100001', 'member10', 'Member 10', 'user10@example.com', '13800000010', 'active', 0),
            ('11', '100001', 'member11', 'Member 11', 'user11@example.com', '13800000011', 'active', 0);
        INSERT INTO iam_organization (id, tenant_id, status) VALUES
            ('999999901', '100001', 'active');
        INSERT INTO iam_organization_membership
            (id, tenant_id, organization_id, user_id, status, is_primary, display_name, membership_kind)
        VALUES
            ('m-201', '100001', '999999901', '201', 'active', 1, 'Restricted Actor', 'member'),
            ('m-203', '100001', '999999901', '203', 'active', 1, 'Membership Reader Actor', 'member'),
            ('m-204', '100001', '999999901', '204', 'active', 1, 'Full Seat Admin Actor', 'member'),
            ('m-2', '100001', '999999901', '2', 'active', 1, 'Member 2', 'member'),
            ('m-3', '100001', '999999901', '3', 'active', 1, 'Member 3', 'member'),
            ('m-4', '100001', '999999901', '4', 'active', 1, 'Member 4', 'member'),
            ('m-5', '100001', '999999901', '5', 'active', 1, 'Member 5', 'member'),
            ('m-6', '100001', '999999901', '6', 'active', 1, 'Member 6', 'member'),
            ('m-7', '100001', '999999901', '7', 'active', 1, 'Member 7', 'member'),
            ('m-8', '100001', '999999901', '8', 'active', 1, 'Member 8', 'member'),
            ('m-9', '100001', '999999901', '9', 'active', 1, 'Member 9', 'member'),
            ('m-10', '100001', '999999901', '10', 'active', 1, 'Member 10', 'member'),
            ('m-11', '100001', '999999901', '11', 'active', 1, 'Member 11', 'member');
        INSERT INTO iam_department (id, tenant_id, organization_id, parent_department_id, name, status) VALUES
            ('dept-sales', '100001', '999999901', NULL, 'Sales', 'active'),
            ('dept-east', '100001', '999999901', 'dept-sales', 'Sales East', 'active'),
            ('dept-support', '100001', '999999901', NULL, 'Support', 'active');
        INSERT INTO iam_department_closure
            (tenant_id, organization_id, ancestor_department_id, descendant_department_id, depth)
        VALUES
            ('100001', '999999901', 'dept-sales', 'dept-sales', 0),
            ('100001', '999999901', 'dept-east', 'dept-east', 0),
            ('100001', '999999901', 'dept-support', 'dept-support', 0),
            ('100001', '999999901', 'dept-sales', 'dept-east', 1);
        INSERT INTO iam_department_assignment
            (id, tenant_id, organization_id, organization_membership_id, user_id, department_id, status, effective_from, effective_to)
        VALUES
            ('a-201-sales', '100001', '999999901', 'm-201', '201', 'dept-sales', 'active', NULL, NULL),
            ('a-203-sales', '100001', '999999901', 'm-203', '203', 'dept-sales', 'active', NULL, NULL),
            ('a-204-sales', '100001', '999999901', 'm-204', '204', 'dept-sales', 'active', NULL, NULL),
            ('a-2-sales', '100001', '999999901', 'm-2', '2', 'dept-sales', 'active', NULL, NULL),
            ('a-3-support', '100001', '999999901', 'm-3', '3', 'dept-support', 'active', NULL, NULL),
            ('a-4-sales', '100001', '999999901', 'm-4', '4', 'dept-sales', 'active', NULL, NULL),
            ('a-5-support', '100001', '999999901', 'm-5', '5', 'dept-support', 'active', NULL, NULL),
            ('a-6-east', '100001', '999999901', 'm-6', '6', 'dept-east', 'active', NULL, NULL),
            ('a-7-sales', '100001', '999999901', 'm-7', '7', 'dept-sales', 'active', NULL, NULL),
            ('a-8-sales', '100001', '999999901', 'm-8', '8', 'dept-sales', 'active', NULL, NULL),
            ('a-9-support', '100001', '999999901', 'm-9', '9', 'dept-support', 'active', NULL, NULL),
            ('a-10-sales', '100001', '999999901', 'm-10', '10', 'dept-sales', 'active', NULL, NULL),
            ('a-11-sales', '100001', '999999901', 'm-11', '11', 'dept-sales', 'active', NULL, NULL);
        INSERT INTO iam_user_identity (id, tenant_id, user_id, provider, subject, created_at) VALUES
            ('identity-2', '100001', '2', 'oneid', 'one-2', '2026-01-01T00:00:00Z'),
            ('identity-3', '100001', '3', 'oneid', 'one-3', '2026-01-01T00:00:00Z'),
            ('identity-4', '100001', '4', 'oneid', 'one-4', '2026-01-01T00:00:00Z'),
            ('identity-5', '100001', '5', 'oneid', 'one-5', '2026-01-01T00:00:00Z'),
            ('identity-6', '100001', '6', 'oneid', 'one-6', '2026-01-01T00:00:00Z'),
            ('identity-7', '100001', '7', 'oneid', 'one-7', '2026-01-01T00:00:00Z'),
            ('identity-8', '100001', '8', 'oneid', 'one-8', '2026-01-01T00:00:00Z'),
            ('identity-9', '100001', '9', 'oneid', 'one-9', '2026-01-01T00:00:00Z'),
            ('identity-10', '100001', '10', 'oneid', 'one-10', '2026-01-01T00:00:00Z'),
            ('identity-11', '100001', '11', 'oneid', 'one-11', '2026-01-01T00:00:00Z');
        INSERT INTO iam_role
            (id, tenant_id, organization_id, code, status, role_class, standard) VALUES
            ('role-restricted', '100001', '999999901', 'custom_team_seat_restricted', 'active',
             'tenant_custom', 0),
            ('role-basic', '100001', '999999901', 'custom_membership_reader_with_app_orders',
             'active', 'tenant_custom', 0),
            ('role-full', '100001', '0', 'org_team_seat_admin', 'active',
             'domain_standard', 1);
        INSERT INTO iam_permission (id, code, status) VALUES
            ('perm-seat-read', 'commerce.memberships.seats.read', 'active'),
            ('perm-seat-manage', 'commerce.memberships.seats.manage', 'active'),
            ('perm-seat-export', 'commerce.memberships.seats.export', 'active'),
            ('perm-membership-read', 'commerce.memberships.read', 'active'),
            ('perm-app-order-read', 'iam.enterprise_orders.read', 'active'),
            ('perm-app-order-manage', 'iam.enterprise_orders.manage', 'active'),
            ('perm-app-seat-export', 'iam.enterprise_seats.export', 'active'),
            ('perm-iam-org-read', 'iam.organizations.read', 'active'),
            ('perm-iam-memberships-read', 'iam.memberships.read', 'active');
        INSERT INTO iam_role_permission (tenant_id, role_id, permission_id) VALUES
            ('100001', 'role-restricted', 'perm-seat-read'),
            ('100001', 'role-restricted', 'perm-seat-manage'),
            ('100001', 'role-basic', 'perm-membership-read'),
            ('100001', 'role-basic', 'perm-app-order-read'),
            ('100001', 'role-basic', 'perm-app-order-manage'),
            ('100001', 'role-basic', 'perm-app-seat-export'),
            ('100001', 'role-basic', 'perm-iam-org-read'),
            ('100001', 'role-basic', 'perm-iam-memberships-read'),
            ('100001', 'role-full', 'perm-seat-read'),
            ('100001', 'role-full', 'perm-seat-manage'),
            ('100001', 'role-full', 'perm-seat-export');
        INSERT INTO iam_role_binding
            (id, tenant_id, organization_id, role_id, principal_kind, principal_id, scope_kind,
             scope_id, effect, data_scope_kind, effective_from, effective_to, status)
        VALUES
            ('binding-restricted', '100001', '999999901', 'role-restricted', 'user', '201',
             'department', 'dept-sales', 'allow', 'department_and_children', NULL, NULL, 'active'),
            ('binding-basic', '100001', '999999901', 'role-basic', 'user', '203',
             'organization', '999999901', 'allow', 'organization', NULL, NULL, 'active'),
            ('binding-full', '100001', '999999901', 'role-full', 'user', '204',
             'organization', '999999901', 'allow', 'organization', NULL, NULL, 'active');
        "#,
    )
    .execute(pool)
    .await
    .expect("seed IAM role, permission, binding and department facts");
}

async fn seed_team_subscription(pool: &PgPool) {
    sqlx::query(
        "INSERT INTO membership_plan
            (id, tenant_id, organization_id, category, audience, plan_no, name, rank, status,
             created_at, updated_at)
         VALUES ('plan-http-flow', '100001', '0', 'token', 'team', 'plan-http-flow',
                 'Team Plan HTTP Flow', 1, 'active', NOW(), NOW())",
    )
    .execute(pool)
    .await
    .expect("insert the team plan");
    sqlx::query(
        "INSERT INTO membership_subscription
            (id, tenant_id, organization_id, subscription_no, subject_type, subject_id,
             owner_user_id, plan_id, package_id, current_period_id, source_order_id, status,
             starts_at, expires_at, seats_purchased, seats_used, seat_policy, auto_assign_seat,
             organization_binding_status, created_at, updated_at)
         VALUES ('sub-http-e2e-flows', '100001', 0, 'sub-http-e2e-flows', 'organization', '999999901',
                 '204', 'plan-http-flow', 'package-http-flow', 'period-http-flow', 'order-http-flow',
                 'active', '2026-01-01T00:00:00Z', '2099-01-01T00:00:00Z', 8, 0, 'strict', 1,
                 'bound', NOW(), NOW())",
    )
    .execute(pool)
    .await
    .expect("insert the bound team subscription");
}

/// Policies created by the shared HTTP seeding: the AUTO policy on the child
/// department seats user 6 and the LOGIN policy on the parent seats user 7
/// after an explicit login trigger.
struct SeededPolicies {
    auto_policy_id: String,
    login_policy_id: String,
}

async fn seed_seat_flow_state(app: &Router, pool: &PgPool) -> SeededPolicies {
    // Direct occupancy: 2 (active, in scope), 4 (in scope, then suspended),
    // 5 (out of scope). The full-organization role may seat all of them.
    for user_id in ["2", "4", "5"] {
        let response = send(
            app,
            Method::POST,
            SEATS_PATH,
            Some("full"),
            Some(json!({ "userId": user_id })),
        )
        .await;
        assert_created(&response, "seed direct seat assignment");
        assert_eq!(response.body["data"]["item"]["userId"], json!(user_id));
    }
    sqlx::query(
        "UPDATE membership_seat_assignment
            SET state = 'suspended'
          WHERE subscription_id = 'sub-http-e2e-flows' AND user_id = '4'",
    )
    .execute(pool)
    .await
    .expect("suspend the in-scope user 4 seat");

    let auto_policy = send(
        app,
        Method::POST,
        POLICIES_PATH,
        Some("full"),
        Some(json!({ "departmentId": "dept-east", "allocationType": "auto" })),
    )
    .await;
    assert_created(&auto_policy, "seed auto policy on dept-east");
    assert_eq!(
        auto_policy.body["data"]["item"]["allocatedCount"],
        json!(1),
        "auto policy must allocate dept-east member 6"
    );
    let auto_policy_id = auto_policy.body["data"]["item"]["policyId"]
        .as_str()
        .expect("auto policy id")
        .to_owned();

    let login_policy = send(
        app,
        Method::POST,
        POLICIES_PATH,
        Some("full"),
        Some(json!({ "departmentId": "dept-sales", "allocationType": "login" })),
    )
    .await;
    assert_created(&login_policy, "seed login policy on dept-sales");
    assert_eq!(
        login_policy.body["data"]["item"]["allocatedCount"],
        json!(0),
        "login policy must not allocate before its trigger"
    );
    let login_policy_id = login_policy.body["data"]["item"]["policyId"]
        .as_str()
        .expect("login policy id")
        .to_owned();

    // Explicit LOGIN trigger by the department-scoped manager for an in-scope
    // member covered by the login policy.
    let login = send(
        app,
        Method::POST,
        &format!("{SEATS_PATH}/login"),
        Some("restricted"),
        Some(json!({ "userId": "7" })),
    )
    .await;
    assert_ok(&login, "seed login-triggered seat");
    assert_eq!(login.body["data"]["item"]["userId"], json!("7"));
    assert_eq!(
        login.body["data"]["item"]["firstSource"],
        json!("dept_login")
    );

    SeededPolicies {
        auto_policy_id,
        login_policy_id,
    }
}

async fn occupied_seat_count(pool: &PgPool) -> i64 {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM membership_seat_assignment
          WHERE tenant_id = '100001' AND subscription_id = 'sub-http-e2e-flows'
            AND state IN ('active', 'suspended')",
    )
    .fetch_one(pool)
    .await
    .expect("count occupied seats")
}

async fn seat_rows_snapshot(pool: &PgPool) -> String {
    sqlx::query_scalar(
        "SELECT COALESCE(string_agg(
                    CAST(id AS TEXT) || ':' || CAST(user_id AS TEXT) || ':' || state || ':' ||
                        COALESCE(first_source, ''),
                    ',' ORDER BY id), '')
           FROM membership_seat_assignment
          WHERE tenant_id = '100001' AND subscription_id = 'sub-http-e2e-flows'",
    )
    .fetch_one(pool)
    .await
    .expect("read the seat-row snapshot")
}

fn seat_users(response: &HttpResponse) -> Vec<String> {
    let mut users: Vec<String> = response.body["data"]["items"]
        .as_array()
        .expect("seat items array")
        .iter()
        .map(|item| item["userId"].as_str().expect("seat userId").to_owned())
        .collect();
    users.sort();
    users
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires a local PostgreSQL server for the disposable HTTP E2E run"]
async fn new_team_seat_http_flows_are_enforced_through_real_routes() {
    let (admin, pool, schema) = isolated_database().await;
    apply_membership_schema(&pool).await;
    apply_iam_directory_schema(&pool).await;
    seed_team_subscription(&pool).await;
    let availability = FakeServiceAvailability::new(true);
    let app = test_router(&pool, Arc::clone(&availability));
    let policies = seed_seat_flow_state(&app, &pool).await;
    assert_eq!(occupied_seat_count(&pool).await, 5);

    // ---- overview read state: subscription / version / availability ---------
    let overview = send(
        &app,
        Method::GET,
        &format!("{SEATS_PATH}/overview"),
        Some("restricted"),
        None,
    )
    .await;
    assert_ok(&overview, "restricted overview");
    let item = &overview.body["data"]["item"];
    assert_eq!(item["organizationId"], json!(ORGANIZATION));
    assert_eq!(item["managementScope"], json!("departments"));
    assert_eq!(item["inScopeSeatsUsed"], json!(4));
    assert_eq!(item["seatsUsed"], json!(5));
    assert_eq!(item["seatsPurchased"], json!(8));
    assert_eq!(item["subscriptionStatus"], json!("active"));
    assert!(
        item["subscriptionExpiresAt"]
            .as_str()
            .is_some_and(|value| value.contains("2099-01-01")),
        "overview must carry the subscription expiry: {item}"
    );
    assert_eq!(item["serviceAvailability"], json!("available"));
    assert_eq!(item["serviceUnavailableReason"], Value::Null);
    let version: i64 = sqlx::query_scalar(
        "SELECT version FROM membership_subscription WHERE id = 'sub-http-e2e-flows'",
    )
    .fetch_one(&pool)
    .await
    .expect("read the subscription version");
    assert!(version > 0, "seat writes must advance the subscription version");
    assert_eq!(
        item["subscriptionVersion"],
        json!(version.to_string()),
        "subscriptionVersion must be the decimal string version of the subscription row"
    );

    // ---- list filters (q / source / state), pagination and scoped totals -----
    let all_restricted = send(
        &app,
        Method::GET,
        &format!("{SEATS_PATH}?page=1&page_size=20"),
        Some("restricted"),
        None,
    )
    .await;
    assert_ok(&all_restricted, "restricted unfiltered seat list");
    assert_eq!(
        all_restricted.body["data"]["pageInfo"]["totalItems"],
        json!("4"),
        "restricted total counts only in-scope occupied seats (2,4,6,7)"
    );
    assert_eq!(
        seat_users(&all_restricted),
        vec!["2", "4", "6", "7"],
        "restricted list must never disclose out-of-scope user 5"
    );
    assert_eq!(
        all_restricted.body["data"]["pageInfo"]["hasMore"],
        json!(false)
    );

    let all_full = send(
        &app,
        Method::GET,
        &format!("{SEATS_PATH}?page=1&page_size=20"),
        Some("full"),
        None,
    )
    .await;
    assert_ok(&all_full, "full unfiltered seat list");
    assert_eq!(
        all_full.body["data"]["pageInfo"]["totalItems"],
        json!("5")
    );
    assert_eq!(seat_users(&all_full), vec!["2", "4", "5", "6", "7"]);

    // Pagination under a filter: active in-scope seats are 2, 6, 7.
    let active_page1 = send(
        &app,
        Method::GET,
        &format!("{SEATS_PATH}?page=1&page_size=2&state=active"),
        Some("restricted"),
        None,
    )
    .await;
    assert_ok(&active_page1, "restricted active filter page 1");
    assert_eq!(
        active_page1.body["data"]["pageInfo"]["totalItems"],
        json!("3")
    );
    assert_eq!(
        active_page1.body["data"]["items"].as_array().map(Vec::len),
        Some(2)
    );
    assert_eq!(
        active_page1.body["data"]["pageInfo"]["hasMore"],
        json!(true)
    );
    let active_page2 = send(
        &app,
        Method::GET,
        &format!("{SEATS_PATH}?page=2&page_size=2&state=active"),
        Some("restricted"),
        None,
    )
    .await;
    assert_ok(&active_page2, "restricted active filter page 2");
    assert_eq!(
        active_page2.body["data"]["pageInfo"]["totalItems"],
        json!("3"),
        "total must stay stable across pages"
    );
    assert_eq!(
        active_page2.body["data"]["items"].as_array().map(Vec::len),
        Some(1)
    );
    assert_eq!(
        active_page2.body["data"]["pageInfo"]["hasMore"],
        json!(false)
    );
    let mut active_users = seat_users(&active_page1);
    active_users.extend(seat_users(&active_page2));
    active_users.sort();
    assert_eq!(active_users, vec!["2", "6", "7"]);

    let suspended = send(
        &app,
        Method::GET,
        &format!("{SEATS_PATH}?page=1&page_size=20&state=suspended"),
        Some("restricted"),
        None,
    )
    .await;
    assert_ok(&suspended, "restricted suspended filter");
    assert_eq!(
        suspended.body["data"]["pageInfo"]["totalItems"],
        json!("1")
    );
    assert_eq!(seat_users(&suspended), vec!["4"]);

    for (source, expected_users, expected_first_source) in [
        ("direct", vec!["2", "4"], "direct"),
        ("dept_auto", vec!["6"], "dept_auto"),
        ("dept_login", vec!["7"], "dept_login"),
    ] {
        let filtered = send(
            &app,
            Method::GET,
            &format!("{SEATS_PATH}?page=1&page_size=20&source={source}"),
            Some("restricted"),
            None,
        )
        .await;
        assert_ok(&filtered, "restricted source filter");
        assert_eq!(
            seat_users(&filtered),
            expected_users,
            "source={source} must match the active supporting claim"
        );
        for row in filtered.body["data"]["items"]
            .as_array()
            .expect("filtered seat items")
        {
            assert_eq!(row["firstSource"], json!(expected_first_source));
            assert!(
                row["supportingSources"]
                    .as_array()
                    .is_some_and(|sources| sources.iter().any(|value| value == &json!(source))),
                "supportingSources must include the filtered source: {row}"
            );
        }
    }
    let external = send(
        &app,
        Method::GET,
        &format!("{SEATS_PATH}?page=1&page_size=20&source=external"),
        Some("restricted"),
        None,
    )
    .await;
    assert_ok(&external, "restricted external source filter");
    assert_eq!(external.body["data"]["items"].as_array().map(Vec::len), Some(0));

    // Scoped q search over the IAM-owned identity projection, including
    // email/phone/OneID/username/display name. Out-of-scope matches stay hidden.
    for (needle, expected_user) in [
        ("Member%202", "2"),
        ("one-6", "6"),
        ("user7@example.com", "7"),
        ("13800000004", "4"),
        ("member7", "7"),
    ] {
        let found = send(
            &app,
            Method::GET,
            &format!("{SEATS_PATH}?page=1&page_size=20&q={needle}"),
            Some("restricted"),
            None,
        )
        .await;
        assert_ok(&found, "restricted scoped identity search");
        assert_eq!(found.body["data"]["pageInfo"]["totalItems"], json!("1"));
        assert_eq!(seat_users(&found), vec![expected_user]);
    }
    let hidden = send(
        &app,
        Method::GET,
        &format!("{SEATS_PATH}?page=1&page_size=20&q=Member%205"),
        Some("restricted"),
        None,
    )
    .await;
    assert_ok(&hidden, "restricted out-of-scope search");
    assert_eq!(hidden.body["data"]["pageInfo"]["totalItems"], json!("0"));
    let visible_full = send(
        &app,
        Method::GET,
        &format!("{SEATS_PATH}?page=1&page_size=20&q=Member%205"),
        Some("full"),
        None,
    )
    .await;
    assert_ok(&visible_full, "full out-of-scope search");
    assert_eq!(seat_users(&visible_full), vec!["5"]);

    // Scoped identity fields are projected and contact data is masked.
    let identity = send(
        &app,
        Method::GET,
        &format!("{SEATS_PATH}?page=1&page_size=20&q=Member%202"),
        Some("restricted"),
        None,
    )
    .await;
    assert_ok(&identity, "restricted search by display name");
    let row = &identity.body["data"]["items"][0];
    assert_eq!(row["userId"], json!("2"));
    assert_eq!(row["memberName"], json!("Member 2"));
    assert_eq!(row["memberUsername"], json!("member2"));
    assert_eq!(row["memberOneId"], json!("one-2"));
    assert_eq!(row["memberEmail"], json!("u***@example.com"));
    assert_eq!(row["memberPhone"], json!("138****0002"));
    assert_eq!(row["firstSource"], json!("direct"));
    assert_eq!(row["supportingSources"], json!(["direct"]));
    assert_eq!(row["supportingCount"], json!(1));
    assert_eq!(row["primarySource"], json!("direct"));
    let body_text = identity.body.to_string();
    assert!(
        !body_text.contains("user2@example.com") && !body_text.contains("13800000002"),
        "raw email/phone must never reach the wire: {body_text}"
    );

    // Invalid list filters are typed 400 validation problems.
    for (query, expected_reason) in [
        ("state=revoked", "invalid_seat_filter"),
        ("source=api", "invalid_seat_filter"),
    ] {
        let invalid = send(
            &app,
            Method::GET,
            &format!("{SEATS_PATH}?page=1&page_size=20&{query}"),
            Some("restricted"),
            None,
        )
        .await;
        assert_eq!(invalid.status, StatusCode::BAD_REQUEST, "{query}");
        assert_eq!(invalid.body["reason"], json!(expected_reason), "{query}");
    }

    // ---- seat detail/history inside and outside the management scope ---------
    let detail_two = send(
        &app,
        Method::GET,
        &format!("{SEATS_PATH}/2"),
        Some("restricted"),
        None,
    )
    .await;
    assert_ok(&detail_two, "restricted seat detail for in-scope member 2");
    let detail = &detail_two.body["data"]["item"];
    assert_eq!(detail["userId"], json!("2"));
    assert_eq!(detail["firstSource"], json!("direct"));
    assert_eq!(detail["supportingSources"], json!(["direct"]));
    assert_eq!(detail["supportingCount"], json!(1));
    assert_eq!(detail["primarySource"], json!("direct"));
    assert_eq!(detail["state"], json!("active"));
    assert_eq!(detail["currentAssignment"]["userId"], json!("2"));
    assert_eq!(detail["currentAssignment"]["memberEmail"], json!("u***@example.com"));
    assert_eq!(detail["currentAssignment"]["memberPhone"], json!("138****0002"));
    assert!(
        detail["assignments"].as_array().is_some_and(|rows| !rows.is_empty()),
        "detail must include the assignment history"
    );
    assert!(
        detail["sourceClaims"].as_array().is_some_and(|rows| !rows.is_empty()),
        "detail must include the source claim history"
    );
    assert!(
        detail["changeLog"].as_array().is_some_and(|rows| !rows.is_empty()),
        "detail must include the seat change log"
    );

    for (user_id, expected_first_source, expected_state) in [
        ("4", "direct", "suspended"),
        ("6", "dept_auto", "active"),
        ("7", "dept_login", "active"),
    ] {
        let response = send(
            &app,
            Method::GET,
            &format!("{SEATS_PATH}/{user_id}"),
            Some("restricted"),
            None,
        )
        .await;
        assert_ok(&response, "restricted seat detail");
        let detail = &response.body["data"]["item"];
        assert_eq!(detail["firstSource"], json!(expected_first_source));
        assert_eq!(detail["state"], json!(expected_state));
        assert_eq!(detail["supportingSources"], json!([expected_first_source]));
        assert_eq!(detail["primarySource"], json!(expected_first_source));
        assert_eq!(detail["supportingCount"], json!(1));
    }

    let out_of_scope_detail = send(
        &app,
        Method::GET,
        &format!("{SEATS_PATH}/5"),
        Some("restricted"),
        None,
    )
    .await;
    let missing_detail = send(
        &app,
        Method::GET,
        &format!("{SEATS_PATH}/999999999"),
        Some("restricted"),
        None,
    )
    .await;
    assert_eq!(out_of_scope_detail.status, StatusCode::NOT_FOUND);
    assert_eq!(missing_detail.status, StatusCode::NOT_FOUND);
    assert_eq!(out_of_scope_detail.body["reason"], json!("seat_assignment_not_found"));
    assert_eq!(
        comparable_problem(&out_of_scope_detail),
        comparable_problem(&missing_detail),
        "out-of-scope and nonexistent detail targets must be indistinguishable"
    );
    let full_detail_five = send(
        &app,
        Method::GET,
        &format!("{SEATS_PATH}/5"),
        Some("full"),
        None,
    )
    .await;
    assert_ok(&full_detail_five, "full-organization seat detail for member 5");

    // ---- audit list: full-organization only, paginated ----------------------
    let audit_before: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM membership_change_log
          WHERE tenant_id = '100001' AND organization_id = '999999901'
            AND subscription_id = 'sub-http-e2e-flows' AND action LIKE 'seat_%'",
    )
    .fetch_one(&pool)
    .await
    .expect("count seat audit rows");
    assert!(audit_before >= 5, "seed writes must be audited: {audit_before}");

    let audit_page = send(
        &app,
        Method::GET,
        &format!("{SEATS_PATH}/audit?page=1&page_size=2"),
        Some("full"),
        None,
    )
    .await;
    assert_ok(&audit_page, "full-organization seat audit page");
    assert_eq!(
        audit_page.body["data"]["pageInfo"]["totalItems"],
        json!(audit_before.to_string())
    );
    assert_eq!(
        audit_page.body["data"]["items"].as_array().map(Vec::len),
        Some(2)
    );
    assert_eq!(audit_page.body["data"]["pageInfo"]["hasMore"], json!(true));
    let audit_entry = &audit_page.body["data"]["items"][0];
    for field in [
        "id",
        "action",
        "outcome",
        "reason",
        "userId",
        "actorUserId",
        "actorType",
        "actorRole",
        "actorScope",
        "batchId",
        "detail",
        "createdAt",
        "subscriptionId",
    ] {
        assert!(
            audit_entry.get(field).is_some(),
            "audit entry must expose {field}: {audit_entry}"
        );
    }
    assert_eq!(audit_entry["subscriptionId"], json!("sub-http-e2e-flows"));
    assert!(
        audit_entry["action"]
            .as_str()
            .is_some_and(|action| action.starts_with("seat_")),
        "audit must only page seat_* actions: {audit_entry}"
    );

    // A department-scoped read+manage role must not read the full-org audit.
    let restricted_audit = send(
        &app,
        Method::GET,
        &format!("{SEATS_PATH}/audit?page=1&page_size=20"),
        Some("restricted"),
        None,
    )
    .await;
    assert_eq!(
        restricted_audit.status,
        StatusCode::FORBIDDEN,
        "restricted audit must be denied: {}",
        restricted_audit.body
    );
    assert_eq!(
        restricted_audit.body["reason"],
        json!("seat_audit_full_scope_required")
    );
    assert_eq!(
        restricted_audit.body["code"],
        json!(40301),
        "audit denial must use the platform forbidden code"
    );

    // Ordinary membership / application-order permissions grant no new seat
    // operation either (the full denial matrix for old operations is in the
    // existing `team_seat_http_e2e_live_postgres` test).
    for (method, uri, body) in [
        (
            Method::GET,
            format!("{SEATS_PATH}?page=1&page_size=20&q=Member%202"),
            None,
        ),
        (Method::GET, format!("{SEATS_PATH}/2"), None),
        (Method::GET, format!("{SEATS_PATH}/audit"), None),
        (
            Method::POST,
            format!("{SEATS_PATH}/bulk_release"),
            Some(json!({ "userIds": ["2"], "idempotencyKey": "basic-denied" })),
        ),
        (
            Method::POST,
            format!("{POLICIES_PATH}/{}/delete?keep_assigned=false", policies.auto_policy_id),
            None,
        ),
    ] {
        let denied = send(&app, method.clone(), &uri, Some("basic"), body).await;
        assert_eq!(
            denied.status,
            StatusCode::FORBIDDEN,
            "basic role must be denied {method} {uri}: {}",
            denied.body
        );
        assert_eq!(
            denied.body["reason"],
            json!("seat_management_forbidden"),
            "basic role must be denied with the seat management reason: {uri}"
        );
    }

    // ---- availability gate: refuse new occupancy while unavailable, allow on recovery
    let seats_before_outage = occupied_seat_count(&pool).await;
    availability.set_available(false);
    let unavailable_overview = send(
        &app,
        Method::GET,
        &format!("{SEATS_PATH}/overview"),
        Some("restricted"),
        None,
    )
    .await;
    assert_ok(&unavailable_overview, "restricted overview while unavailable");
    let item = &unavailable_overview.body["data"]["item"];
    assert_eq!(item["serviceAvailability"], json!("unavailable"));
    assert_eq!(
        item["serviceUnavailableReason"],
        json!("no_usable_token_bank_credits")
    );
    assert_eq!(item["subscriptionStatus"], json!("active"));
    assert!(item["subscriptionExpiresAt"].is_string());
    assert!(item["subscriptionVersion"].is_string());

    let denied_assign = send(
        &app,
        Method::POST,
        SEATS_PATH,
        Some("restricted"),
        Some(json!({ "userId": "8" })),
    )
    .await;
    assert_eq!(
        denied_assign.status,
        StatusCode::CONFLICT,
        "unavailable service must refuse a new in-scope assign: {}",
        denied_assign.body
    );
    assert_eq!(
        denied_assign.body["reason"],
        json!("enterprise_service_unavailable")
    );
    assert!(
        denied_assign.body["detail"]
            .as_str()
            .is_some_and(|message| message.contains("no_usable_token_bank_credits")),
        "availability refusal must expose its stable reason: {}",
        denied_assign.body
    );

    let denied_login = send(
        &app,
        Method::POST,
        &format!("{SEATS_PATH}/login"),
        Some("restricted"),
        Some(json!({ "userId": "10" })),
    )
    .await;
    assert_eq!(
        denied_login.status,
        StatusCode::CONFLICT,
        "unavailable service must refuse a new in-scope login seat: {}",
        denied_login.body
    );
    assert_eq!(
        denied_login.body["reason"],
        json!("enterprise_service_unavailable")
    );
    assert!(
        denied_login.body["detail"]
            .as_str()
            .is_some_and(|message| message.contains("no_usable_token_bank_credits")),
        "login availability refusal must expose its stable reason: {}",
        denied_login.body
    );
    assert_eq!(
        occupied_seat_count(&pool).await,
        seats_before_outage,
        "a refused availability allocation must not create or remove a seat"
    );
    assert!(
        availability.calls() > 0,
        "new occupancy paths must consult the availability port"
    );

    availability.set_available(true);
    let available_overview = send(
        &app,
        Method::GET,
        &format!("{SEATS_PATH}/overview"),
        Some("restricted"),
        None,
    )
    .await;
    assert_ok(&available_overview, "restricted overview after recovery");
    let item = &available_overview.body["data"]["item"];
    assert_eq!(item["serviceAvailability"], json!("available"));
    assert_eq!(item["serviceUnavailableReason"], Value::Null);

    let assign_after_recovery = send(
        &app,
        Method::POST,
        SEATS_PATH,
        Some("restricted"),
        Some(json!({ "userId": "8" })),
    )
    .await;
    assert_created(&assign_after_recovery, "in-scope assign after recovery");
    assert_eq!(
        assign_after_recovery.body["data"]["item"]["userId"],
        json!("8")
    );
    let login_after_recovery = send(
        &app,
        Method::POST,
        &format!("{SEATS_PATH}/login"),
        Some("restricted"),
        Some(json!({ "userId": "10" })),
    )
    .await;
    assert_ok(&login_after_recovery, "in-scope login after recovery");
    assert_eq!(
        login_after_recovery.body["data"]["item"]["userId"],
        json!("10")
    );
    assert_eq!(
        login_after_recovery.body["data"]["item"]["firstSource"],
        json!("dept_login")
    );
    assert_eq!(occupied_seat_count(&pool).await, 7);

    // ---- bulk release: per-item success/skipped/failed + idempotent replay --
    let bulk_request = json!({
        "userIds": ["2", "6", "11", "5"],
        "idempotencyKey": "http-e2e-bulk-1"
    });
    let bulk = send(
        &app,
        Method::POST,
        &format!("{SEATS_PATH}/bulk_release"),
        Some("restricted"),
        Some(bulk_request.clone()),
    )
    .await;
    assert_ok(&bulk, "restricted bulk release");
    let bulk_item = &bulk.body["data"]["item"];
    assert!(
        bulk_item["batchId"].as_str().is_some_and(|value| !value.is_empty()),
        "bulk release must return a batch id: {bulk_item}"
    );
    let batch_id = bulk_item["batchId"]
        .as_str()
        .expect("bulk release batch id")
        .to_owned();
    assert_eq!(
        bulk_item["items"],
        json!([
            { "userId": "2", "status": "success", "reason": null },
            { "userId": "6", "status": "skipped", "reason": "auto_assigned" },
            { "userId": "11", "status": "skipped", "reason": "not_assigned" },
            { "userId": "5", "status": "failed", "reason": "not_in_scope" }
        ])
    );
    assert_eq!(bulk_item["successCount"], json!(1));
    assert_eq!(bulk_item["skippedCount"], json!(2));
    assert_eq!(bulk_item["failedCount"], json!(1));
    assert_eq!(bulk_item["seatsUsed"], json!(6));
    assert_eq!(bulk_item["seatsPurchased"], json!(8));
    assert_eq!(occupied_seat_count(&pool).await, 6);
    let released_detail = send(
        &app,
        Method::GET,
        &format!("{SEATS_PATH}/2"),
        Some("restricted"),
        None,
    )
    .await;
    assert_ok(&released_detail, "released member detail retains history");
    let released = &released_detail.body["data"]["item"];
    assert_eq!(released["firstSource"], json!("direct"));
    assert_eq!(released["state"], Value::Null);
    assert!(
        released["assignments"]
            .as_array()
            .is_some_and(|rows| rows.iter().any(|row| row["state"] == json!("revoked"))),
        "released grant must remain visible in the assignment history: {released}"
    );

    let bulk_audits: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM membership_change_log
          WHERE tenant_id = '100001' AND organization_id = '999999901'
            AND subscription_id = 'sub-http-e2e-flows' AND action = 'seat_bulk_release'
            AND metadata->>'batchId' = $1",
    )
    .bind(&batch_id)
    .fetch_one(&pool)
    .await
    .expect("count bulk-release audit rows");
    assert_eq!(bulk_audits, 4, "one audit row per requested item");

    let snapshot_before_replay = seat_rows_snapshot(&pool).await;
    let replay = send(
        &app,
        Method::POST,
        &format!("{SEATS_PATH}/bulk_release"),
        Some("restricted"),
        Some(bulk_request),
    )
    .await;
    assert_ok(&replay, "bulk release idempotent replay");
    assert_eq!(
        replay.body["data"]["item"], bulk.body["data"]["item"],
        "a repeated idempotencyKey must replay the stored per-item result"
    );
    assert_eq!(
        seat_rows_snapshot(&pool).await,
        snapshot_before_replay,
        "replay must not mutate seat rows"
    );
    let bulk_audits_after_replay: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM membership_change_log
          WHERE tenant_id = '100001' AND organization_id = '999999901'
            AND subscription_id = 'sub-http-e2e-flows' AND action = 'seat_bulk_release'
            AND metadata->>'batchId' = $1",
    )
    .bind(&batch_id)
    .fetch_one(&pool)
    .await
    .expect("count bulk-release audit rows after replay");
    assert_eq!(
        bulk_audits_after_replay, 4,
        "replay must not write a second batch audit"
    );

    // ---- policy disposition delete result: released / retained / converted ----
    let delete_auto = send(
        &app,
        Method::POST,
        &format!(
            "{POLICIES_PATH}/{}/delete?keep_assigned=false",
            policies.auto_policy_id
        ),
        Some("full"),
        None,
    )
    .await;
    assert_ok(&delete_auto, "delete auto policy releasing final-support grants");
    let deletion = &delete_auto.body["data"]["item"];
    assert_eq!(deletion["policyId"], json!(policies.auto_policy_id));
    assert_eq!(deletion["releasedCount"], json!(1));
    assert_eq!(deletion["retainedCount"], json!(0));
    assert_eq!(deletion["convertedToDirectCount"], json!(0));
    assert_eq!(deletion["seatsUsed"], json!(5));
    assert_eq!(deletion["seatsPurchased"], json!(8));
    assert_eq!(occupied_seat_count(&pool).await, 5);

    let delete_login = send(
        &app,
        Method::POST,
        &format!(
            "{POLICIES_PATH}/{}/delete?keep_assigned=true",
            policies.login_policy_id
        ),
        Some("full"),
        None,
    )
    .await;
    assert_ok(&delete_login, "delete login policy keeping final-support grants");
    let deletion = &delete_login.body["data"]["item"];
    assert_eq!(deletion["policyId"], json!(policies.login_policy_id));
    assert_eq!(deletion["releasedCount"], json!(0));
    // The login policy supports two grants: user 7 from the explicit seed
    // trigger and user 10 from the post-recovery login trigger.
    assert_eq!(deletion["retainedCount"], json!(2));
    assert_eq!(deletion["convertedToDirectCount"], json!(2));
    assert_eq!(deletion["seatsUsed"], json!(5));
    assert_eq!(deletion["seatsPurchased"], json!(8));
    assert_eq!(occupied_seat_count(&pool).await, 5);

    // The kept grant is now supported only by DIRECT; firstSource stays
    // immutable at dept_login and is still reported on list/detail.
    let no_login_claims = send(
        &app,
        Method::GET,
        &format!("{SEATS_PATH}?page=1&page_size=20&source=dept_login"),
        Some("restricted"),
        None,
    )
    .await;
    assert_ok(&no_login_claims, "list after login policy deletion");
    assert_eq!(
        no_login_claims.body["data"]["items"].as_array().map(Vec::len),
        Some(0)
    );
    let kept_seven = send(
        &app,
        Method::GET,
        &format!("{SEATS_PATH}/7"),
        Some("restricted"),
        None,
    )
    .await;
    assert_ok(&kept_seven, "kept member 7 detail after policy deletion");
    let kept = &kept_seven.body["data"]["item"];
    assert_eq!(kept["firstSource"], json!("dept_login"));
    assert_eq!(kept["supportingSources"], json!(["direct"]));
    assert_eq!(kept["primarySource"], json!("direct"));
    assert_eq!(kept["supportingCount"], json!(1));

    let policies_after: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM membership_seat_policy
          WHERE tenant_id = '100001' AND organization_id = '999999901'
            AND subscription_id = 'sub-http-e2e-flows' AND state = 'active'",
    )
    .fetch_one(&pool)
    .await
    .expect("count active policies after deletion");
    assert_eq!(policies_after, 0);

    // ---- audit list after the batch and policy mutations --------------------
    let audit_after: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM membership_change_log
          WHERE tenant_id = '100001' AND organization_id = '999999901'
            AND subscription_id = 'sub-http-e2e-flows' AND action LIKE 'seat_%'",
    )
    .fetch_one(&pool)
    .await
    .expect("count seat audit rows after mutations");
    assert!(audit_after > audit_before);
    let audit_full = send(
        &app,
        Method::GET,
        &format!("{SEATS_PATH}/audit?page=1&page_size=100"),
        Some("full"),
        None,
    )
    .await;
    assert_ok(&audit_full, "full audit after mutations");
    assert_eq!(
        audit_full.body["data"]["pageInfo"]["totalItems"],
        json!(audit_after.to_string())
    );
    let entries = audit_full.body["data"]["items"]
        .as_array()
        .expect("audit entries");
    assert!(entries.iter().any(|entry| {
        entry["action"] == json!("seat_bulk_release")
            && entry["outcome"] == json!("skipped")
            && entry["detail"]["reason"] == json!("auto_assigned")
            && entry["batchId"] == json!(batch_id)
    }));
    assert!(entries.iter().any(|entry| {
        entry["action"] == json!("seat_bulk_release")
            && entry["outcome"] == json!("failure")
            && entry["detail"]["reason"] == json!("not_in_scope")
            && entry["batchId"] == json!(batch_id)
    }));
    assert!(entries
        .iter()
        .any(|entry| entry["action"] == json!("seat_policy_delete")));
    assert!(entries
        .iter()
        .any(|entry| entry["action"] == json!("seat_assign")));

    pool.close().await;
    sqlx::query(sqlx::AssertSqlSafe(format!("DROP SCHEMA {schema} CASCADE")))
        .execute(&admin)
        .await
        .expect("drop the disposable schema");
    admin.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires a local PostgreSQL server for the disposable HTTP E2E run"]
async fn new_team_seat_apis_work_through_the_generated_sdk_over_real_http() {
    let (admin, pool, schema) = isolated_database().await;
    apply_membership_schema(&pool).await;
    apply_iam_directory_schema(&pool).await;
    seed_team_subscription(&pool).await;
    let availability = FakeServiceAvailability::new(true);
    let app = test_router(&pool, Arc::clone(&availability));
    let policies = seed_seat_flow_state(&app, &pool).await;
    assert_eq!(occupied_seat_count(&pool).await, 5);

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind a local HTTP listener for the generated SDK");
    let address = listener
        .local_addr()
        .expect("read the local listener address");
    let (shutdown_sender, shutdown_receiver) = tokio::sync::oneshot::channel::<()>();
    let served_app = app.clone();
    let server = tokio::spawn(async move {
        axum::serve(listener, served_app)
            .with_graceful_shutdown(async move {
                let _ = shutdown_receiver.await;
            })
            .await
            .expect("serve the membership app router for the generated SDK");
    });

    let admin_package = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(
        "../../../sdkwork-enterprise-admin/apps/sdkwork-enterprise-admin-pc/packages/sdkwork-enterprise-admin-pc-admin-subscription",
    );
    let admin_package = admin_package
        .canonicalize()
        .expect("locate the enterprise-admin admin-subscription package");
    let vitest_entry = admin_package.join("node_modules/vitest/vitest.mjs");
    assert!(
        vitest_entry.is_file(),
        "expected the enterprise-admin vitest entry at {}",
        vitest_entry.display()
    );
    let mut command = std::process::Command::new("node");
    command
        .arg(&vitest_entry)
        .arg("run")
        .arg("--config")
        .arg("vitest.live.config.ts")
        .arg("tests/teamSeatsSdkLiveHttpNewApis.live.test.ts")
        .arg("--reporter=verbose")
        .current_dir(&admin_package)
        .env("SDKWORK_MEMBERSHIP_LIVE_URL", format!("http://{address}"))
        .env(
            "SDKWORK_MEMBERSHIP_LIVE_RESTRICTED_AUTH_TOKEN",
            AUTH_RESTRICTED,
        )
        .env(
            "SDKWORK_MEMBERSHIP_LIVE_RESTRICTED_ACCESS_TOKEN",
            ACCESS_RESTRICTED,
        )
        .env("SDKWORK_MEMBERSHIP_LIVE_FULL_AUTH_TOKEN", AUTH_FULL)
        .env("SDKWORK_MEMBERSHIP_LIVE_FULL_ACCESS_TOKEN", ACCESS_FULL)
        .env("SDKWORK_MEMBERSHIP_LIVE_AUTO_POLICY_ID", &policies.auto_policy_id)
        .env(
            "SDKWORK_MEMBERSHIP_LIVE_LOGIN_POLICY_ID",
            &policies.login_policy_id,
        )
        .env("NO_COLOR", "1");
    let output = tokio::task::spawn_blocking(move || command.output())
        .await
        .expect("join the generated-SDK vitest process")
        .expect("run the generated-SDK vitest process");
    let _ = shutdown_sender.send(());
    let _ = server.await;
    println!(
        "generated SDK HTTP vitest exit code: {:?}",
        output.status.code()
    );
    println!("{}", String::from_utf8_lossy(&output.stdout));
    eprintln!("{}", String::from_utf8_lossy(&output.stderr));
    assert!(
        output.status.success(),
        "the enterprise-admin generated SDK live HTTP test must pass"
    );

    // The generated-SDK leg must also have replayed the bulk request without
    // writing a second batch audit, and both policies must now be deleted.
    let (bulk_audits, bulk_batches): (i64, i64) = sqlx::query_as(
        "SELECT COUNT(*), COUNT(DISTINCT metadata->>'batchId') FROM membership_change_log
          WHERE tenant_id = '100001' AND organization_id = '999999901'
            AND subscription_id = 'sub-http-e2e-flows' AND action = 'seat_bulk_release'",
    )
    .fetch_one(&pool)
    .await
    .expect("count SDK bulk-release audit rows");
    assert_eq!(bulk_audits, 4, "one audit row per SDK-requested item");
    assert_eq!(
        bulk_batches, 1,
        "SDK replay must reuse one batch and not write a second batch audit"
    );
    let active_policies: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM membership_seat_policy
          WHERE tenant_id = '100001' AND organization_id = '999999901'
            AND subscription_id = 'sub-http-e2e-flows' AND state = 'active'",
    )
    .fetch_one(&pool)
    .await
    .expect("count active policies after the SDK leg");
    assert_eq!(active_policies, 0);

    pool.close().await;
    sqlx::query(sqlx::AssertSqlSafe(format!("DROP SCHEMA {schema} CASCADE")))
        .execute(&admin)
        .await
        .expect("drop the disposable schema");
    admin.close().await;
}
