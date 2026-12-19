//! Live HTTP end-to-end proof for restricted / export-only commercial team seats.
//!
//! This test deliberately goes through the *real* membership app HTTP router:
//!
//! ```text
//! generated SDK or raw HTTP
//!   -> WebFrameworkLayer (auth extraction, manifest auth profile, request context)
//!   -> /app/v3/api/memberships/team/** handler
//!   -> PostgresCommerceMembershipStore
//!   -> SqlxIamOrganizationDirectory (IAM role / permission / binding / department SQL)
//!   -> PostgreSQL
//! ```
//!
//! Only credential signature verification is substituted: `TestPrincipalResolver`
//! maps fixed test token pairs to the canonical `WebRequestPrincipal` that the
//! production IAM resolver would return for those subjects. Tenant, organization,
//! role, permission and management-scope decisions are all live IAM SQL rows.
//!
//! Run with a disposable PostgreSQL schema:
//!
//! ```text
//! cargo test -p sdkwork-routes-membership-app-api \
//!   --test team_seat_http_e2e_live_postgres --offline -- --ignored --nocapture
//! ```

use std::str::FromStr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use async_trait::async_trait;
use axum::body::{to_bytes, Body};
use axum::http::{header, Method, Request, StatusCode};
use axum::Router;
use sdkwork_membership_repository_sqlx::{
    AddTeamSeatBlacklistCommand, AppMembershipStore, AppMembershipTeamScope, AssignTeamSeatCommand,
    PostgresCommerceMembershipStore,
};
use sdkwork_routes_membership_app_api::{
    app_membership_router_with_postgres_pool, APP_API_HTTP_ROUTE_MANIFEST,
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
const EXPORT_ACTOR: &str = "202";
const BASIC_ACTOR: &str = "203";
const FULL_ACTOR: &str = "204";

const AUTH_RESTRICTED: &str = "test-auth-restricted";
const ACCESS_RESTRICTED: &str = "test-access-restricted";
const AUTH_EXPORT: &str = "test-auth-export";
const ACCESS_EXPORT: &str = "test-access-export";
const AUTH_BASIC: &str = "test-auth-basic";
const ACCESS_BASIC: &str = "test-access-basic";
const AUTH_FULL: &str = "test-auth-full";
const ACCESS_FULL: &str = "test-access-full";

fn database_url() -> String {
    std::env::var("SDKWORK_DATABASE_TEST_POSTGRES_URL")
        .or_else(|_| std::env::var("SDKWORK_DATABASE_URL"))
        .unwrap_or_else(|_| {
            "postgresql://sdkwork_ai_dev:sdkworkdev123@127.0.0.1:5432/sdkwork_ai_dev".to_owned()
        })
}

/// Test-only credential resolver. It substitutes signature verification only:
/// the returned principal is the canonical context the production IAM resolver
/// produces from a verified auth/access token pair. Permission and scope remain
/// live IAM decisions made inside the membership store.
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

fn token_pairs() -> [(&'static str, &'static str, &'static str); 4] {
    [
        (AUTH_RESTRICTED, ACCESS_RESTRICTED, RESTRICTED_ACTOR),
        (AUTH_EXPORT, ACCESS_EXPORT, EXPORT_ACTOR),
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

fn test_router(pool: &PgPool) -> Router {
    let router = app_membership_router_with_postgres_pool(pool.clone());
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
        "export" => (AUTH_EXPORT, ACCESS_EXPORT),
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
                // Content-Length. The framework's JSON body guard keys off it,
                // so omitting it here would silently skip production policy.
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

fn assert_no_content(response: &HttpResponse, context: &str) {
    assert_eq!(
        response.status,
        StatusCode::NO_CONTENT,
        "{context}: expected HTTP 204, got {} body={}",
        response.status,
        response.body
    );
}

fn assert_seat_forbidden(response: &HttpResponse, context: &str) {
    assert_eq!(
        response.status,
        StatusCode::FORBIDDEN,
        "{context}: expected HTTP 403, got {} body={}",
        response.status,
        response.body
    );
    assert!(
        response
            .content_type
            .starts_with("application/problem+json"),
        "{context}: deny must be a Problem+json response, got {}",
        response.content_type
    );
    assert_eq!(
        response.body.pointer("/reason"),
        Some(&json!("seat_management_forbidden")),
        "{context}: expected seat_management_forbidden, body={}",
        response.body
    );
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
        "membership_team_http_e2e_{}_{}",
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
    ] {
        sqlx::raw_sql(migration)
            .execute(pool)
            .await
            .expect("apply a membership team-seat migration");
    }
}

/// Minimal IAM-owned tables read by the production directory adapter for
/// management scope, member projection and department closure. The production
/// IAM baseline owns the authoritative schema; these columns match the exact
/// columns `SqlxIamOrganizationDirectory` selects for the team-seat path.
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
            is_primary INTEGER DEFAULT 0, display_name TEXT, membership_kind TEXT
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
            ('100001', '202', 'active'),
            ('100001', '203', 'active'),
            ('100001', '204', 'active'),
            ('100001', '2', 'active'),
            ('100001', '3', 'active'),
            ('100001', '4', 'active'),
            ('100001', '5', 'active'),
            ('100001', '6', 'active'),
            ('100001', '7', 'active'),
            ('100001', '8', 'active'),
            ('100001', '9', 'active');
        INSERT INTO iam_user (id, tenant_id, username, display_name, email, status, is_deleted) VALUES
            ('201', '100001', 'seat_restricted_actor', 'Restricted Actor', 'restricted@example.test', 'active', 0),
            ('202', '100001', 'seat_export_actor', 'Export Actor', 'export@example.test', 'active', 0),
            ('203', '100001', 'membership_reader_actor', 'Membership Reader Actor', 'reader@example.test', 'active', 0),
            ('204', '100001', 'full_seat_admin_actor', 'Full Seat Admin Actor', 'full@example.test', 'active', 0),
            ('2', '100001', 'member2', 'Member 2', 'member2@example.test', 'active', 0),
            ('3', '100001', 'member3', 'Member 3', 'member3@example.test', 'active', 0),
            ('4', '100001', 'member4', 'Member 4', 'member4@example.test', 'active', 0),
            ('5', '100001', 'member5', 'Member 5', 'member5@example.test', 'active', 0),
            ('6', '100001', 'member6', 'Member 6', 'member6@example.test', 'active', 0),
            ('7', '100001', 'member7', 'Member 7', 'member7@example.test', 'active', 0),
            ('8', '100001', 'member8', 'Member 8', 'member8@example.test', 'active', 0),
            ('9', '100001', 'member9', 'Member 9', 'member9@example.test', 'active', 0);
        INSERT INTO iam_organization (id, tenant_id, status) VALUES
            ('999999901', '100001', 'active');
        INSERT INTO iam_organization_membership
            (id, tenant_id, organization_id, user_id, status, is_primary, display_name, membership_kind)
        VALUES
            ('m-201', '100001', '999999901', '201', 'active', 1, 'Restricted Actor', 'member'),
            ('m-202', '100001', '999999901', '202', 'active', 1, 'Export Actor', 'member'),
            ('m-203', '100001', '999999901', '203', 'active', 1, 'Membership Reader Actor', 'member'),
            ('m-204', '100001', '999999901', '204', 'active', 1, 'Full Seat Admin Actor', 'member'),
            ('m-2', '100001', '999999901', '2', 'active', 1, 'Member 2', 'member'),
            ('m-3', '100001', '999999901', '3', 'active', 1, 'Member 3', 'member'),
            ('m-4', '100001', '999999901', '4', 'active', 1, 'Member 4', 'member'),
            ('m-5', '100001', '999999901', '5', 'active', 1, 'Member 5', 'member'),
            ('m-6', '100001', '999999901', '6', 'active', 1, 'Member 6', 'member'),
            ('m-7', '100001', '999999901', '7', 'active', 1, 'Member 7', 'member'),
            ('m-8', '100001', '999999901', '8', 'active', 1, 'Member 8', 'member'),
            ('m-9', '100001', '999999901', '9', 'active', 1, 'Member 9', 'member');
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
            ('a-202-sales', '100001', '999999901', 'm-202', '202', 'dept-sales', 'active', NULL, NULL),
            ('a-203-sales', '100001', '999999901', 'm-203', '203', 'dept-sales', 'active', NULL, NULL),
            ('a-204-sales', '100001', '999999901', 'm-204', '204', 'dept-sales', 'active', NULL, NULL),
            ('a-2-sales', '100001', '999999901', 'm-2', '2', 'dept-sales', 'active', NULL, NULL),
            ('a-3-support', '100001', '999999901', 'm-3', '3', 'dept-support', 'active', NULL, NULL),
            ('a-4-sales', '100001', '999999901', 'm-4', '4', 'dept-sales', 'active', NULL, NULL),
            ('a-4-support', '100001', '999999901', 'm-4', '4', 'dept-support', 'active', NULL, NULL),
            ('a-5-support', '100001', '999999901', 'm-5', '5', 'dept-support', 'active', NULL, NULL),
            ('a-6-east', '100001', '999999901', 'm-6', '6', 'dept-east', 'active', NULL, NULL),
            ('a-7-sales', '100001', '999999901', 'm-7', '7', 'dept-sales', 'active', NULL, NULL),
            ('a-8-sales', '100001', '999999901', 'm-8', '8', 'dept-sales', 'active', NULL, NULL),
            ('a-9-support', '100001', '999999901', 'm-9', '9', 'dept-support', 'active', NULL, NULL);
        INSERT INTO iam_user_identity (id, tenant_id, user_id, provider, subject, created_at) VALUES
            ('identity-2', '100001', '2', 'oneid', 'one-2', '2026-01-01T00:00:00Z'),
            ('identity-3', '100001', '3', 'oneid', 'one-3', '2026-01-01T00:00:00Z'),
            ('identity-4', '100001', '4', 'oneid', 'one-4', '2026-01-01T00:00:00Z'),
            ('identity-5', '100001', '5', 'oneid', 'one-5', '2026-01-01T00:00:00Z'),
            ('identity-6', '100001', '6', 'oneid', 'one-6', '2026-01-01T00:00:00Z'),
            ('identity-7', '100001', '7', 'oneid', 'one-7', '2026-01-01T00:00:00Z'),
            ('identity-8', '100001', '8', 'oneid', 'one-8', '2026-01-01T00:00:00Z'),
            ('identity-9', '100001', '9', 'oneid', 'one-9', '2026-01-01T00:00:00Z');
        INSERT INTO iam_role
            (id, tenant_id, organization_id, code, status, role_class, standard) VALUES
            ('role-restricted', '100001', '999999901', 'custom_team_seat_restricted', 'active',
             'tenant_custom', 0),
            ('role-export', '100001', '999999901', 'custom_team_seat_export_only', 'active',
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
            ('100001', 'role-export', 'perm-seat-export'),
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
            ('binding-export', '100001', '999999901', 'role-export', 'user', '202',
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

async fn seed_team_seat_pool(pool: &PgPool) {
    sqlx::query(
        "INSERT INTO membership_plan
            (id, tenant_id, organization_id, category, audience, plan_no, name, rank, status,
             created_at, updated_at)
         VALUES ('plan-http-e2e', '100001', '0', 'token', 'team', 'plan-http-e2e',
                 'Team Plan HTTP E2E', 1, 'active', NOW(), NOW())",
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
         VALUES ('sub-http-e2e', '100001', 0, 'sub-http-e2e', 'organization', '999999901',
                 '204', 'plan-http-e2e', 'package-http-e2e', 'period-http-e2e', 'order-http-e2e',
                 'active', '2026-01-01T00:00:00Z', '2099-01-01T00:00:00Z', 5, 0, 'strict', 1,
                 'bound', NOW(), NOW())",
    )
    .execute(pool)
    .await
    .expect("insert the bound team subscription");

    let store = PostgresCommerceMembershipStore::new(pool.clone());
    let full_scope = AppMembershipTeamScope {
        tenant_id: TENANT.to_owned(),
        organization_id: ORGANIZATION.to_owned(),
        user_id: FULL_ACTOR.to_owned(),
    };
    for (user_id, requested_at) in [
        ("2", "2026-02-06T00:00:10Z"),
        ("4", "2026-02-06T00:00:11Z"),
        ("5", "2026-02-06T00:00:12Z"),
    ] {
        store
            .assign_team_seat(AssignTeamSeatCommand {
                scope: full_scope.clone(),
                target_user_id: user_id.to_owned(),
                requested_at: requested_at.to_owned(),
            })
            .await
            .expect("seed an occupied seat through the real store");
    }
    sqlx::query(
        "UPDATE membership_seat_assignment
         SET state = 'suspended'
         WHERE subscription_id = 'sub-http-e2e' AND user_id = '4'",
    )
    .execute(pool)
    .await
    .expect("suspend the in-scope user 4 seat");

    for (user_id, requested_at) in [("8", "2026-02-06T00:00:20Z"), ("9", "2026-02-06T00:00:21Z")] {
        store
            .add_team_seat_blacklist(AddTeamSeatBlacklistCommand {
                scope: full_scope.clone(),
                target_user_id: user_id.to_owned(),
                reason: Some("http-e2e scoped-blacklist seed".to_owned()),
                requested_at: requested_at.to_owned(),
            })
            .await
            .expect("seed a blacklist entry through the real store");
    }
}

async fn seat_rows_snapshot(pool: &PgPool) -> String {
    sqlx::query_scalar(
        "SELECT COALESCE(string_agg(
                    CAST(id AS TEXT) || ':' || CAST(user_id AS TEXT) || ':' || state,
                    ',' ORDER BY id), '')
           FROM membership_seat_assignment",
    )
    .fetch_one(pool)
    .await
    .expect("read the seat-row snapshot")
}

/// Every team-seat operation the app API exposes. Used to prove that a caller
/// with ordinary membership/application-order permissions gets no seat power.
fn all_team_seat_operations() -> Vec<(Method, &'static str, Option<Value>)> {
    vec![
        (
            Method::GET,
            "/app/v3/api/memberships/team/seats/overview",
            None,
        ),
        (
            Method::GET,
            "/app/v3/api/memberships/team/seats?page=1&page_size=20",
            None,
        ),
        (
            Method::POST,
            "/app/v3/api/memberships/team/seats",
            Some(json!({ "userId": "7" })),
        ),
        (Method::DELETE, "/app/v3/api/memberships/team/seats/2", None),
        (
            Method::POST,
            "/app/v3/api/memberships/team/seats/export",
            Some(json!({})),
        ),
        (
            Method::POST,
            "/app/v3/api/memberships/team/seats/reconcile",
            None,
        ),
        (
            Method::POST,
            "/app/v3/api/memberships/team/seats/allocate",
            None,
        ),
        (
            Method::PATCH,
            "/app/v3/api/memberships/team/seats/policy",
            Some(json!({ "seatPolicy": "strict", "autoAssignSeat": true })),
        ),
        (
            Method::POST,
            "/app/v3/api/memberships/team/seats/login",
            Some(json!({ "userId": "7" })),
        ),
        (
            Method::GET,
            "/app/v3/api/memberships/team/seat_policies",
            None,
        ),
        (
            Method::POST,
            "/app/v3/api/memberships/team/seat_policies",
            Some(json!({ "departmentId": "dept-sales", "allocationType": "login" })),
        ),
        (
            Method::GET,
            "/app/v3/api/memberships/team/seat_policies/unmet",
            None,
        ),
        (
            Method::PATCH,
            "/app/v3/api/memberships/team/seat_policies/policy-http-e2e",
            Some(json!({ "allocationType": "auto" })),
        ),
        (
            Method::DELETE,
            "/app/v3/api/memberships/team/seat_policies/policy-http-e2e?keep_assigned=false",
            None,
        ),
        (
            Method::GET,
            "/app/v3/api/memberships/team/seat_blacklist",
            None,
        ),
        (
            Method::POST,
            "/app/v3/api/memberships/team/seat_blacklist",
            Some(json!({ "userId": "7", "reason": "denial matrix" })),
        ),
        (
            Method::DELETE,
            "/app/v3/api/memberships/team/seat_blacklist/7",
            None,
        ),
        (
            Method::GET,
            "/app/v3/api/memberships/team/subscription",
            None,
        ),
        (
            Method::POST,
            "/app/v3/api/memberships/team/subscription/bind",
            Some(json!({ "organizationId": "999999901" })),
        ),
        (
            Method::POST,
            "/app/v3/api/memberships/team/subscription/shrink",
            Some(json!({
                "subscriptionId": "sub-http-e2e",
                "expectedVersion": "1",
                "targetSeats": "4",
                "idempotencyKey": "http-e2e-shrink-denied",
                "handlingRef": "http-e2e",
                "futurePeriods": []
            })),
        ),
    ]
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires a local PostgreSQL server for the disposable HTTP E2E run"]
async fn restricted_and_export_only_roles_are_enforced_through_real_team_seat_http_routes() {
    let (admin, pool, schema) = isolated_database().await;
    apply_membership_schema(&pool).await;
    apply_iam_directory_schema(&pool).await;
    seed_team_seat_pool(&pool).await;
    let app = test_router(&pool);

    // ---- real framework authentication: both headers are required -------------
    let anonymous = send(
        &app,
        Method::GET,
        "/app/v3/api/memberships/team/seats/overview",
        None,
        None,
    )
    .await;
    assert_eq!(
        anonymous.status,
        StatusCode::UNAUTHORIZED,
        "a route-manifest-authenticated app route must reject anonymous calls: {}",
        anonymous.body
    );
    let mismatched_pair = {
        let request = Request::builder()
            .method(Method::GET)
            .uri("/app/v3/api/memberships/team/seats/overview")
            .header(header::AUTHORIZATION, format!("Bearer {AUTH_RESTRICTED}"))
            .header("access-token", ACCESS_EXPORT)
            .body(Body::empty())
            .expect("mismatched token request");
        let response = app.clone().oneshot(request).await.expect("router response");
        response.status()
    };
    assert_eq!(
        mismatched_pair,
        StatusCode::UNAUTHORIZED,
        "an auth token paired with another subject's access token must fail authentication"
    );

    // ---- restricted role: read in-scope overview and paginated list ------------
    let overview = send(
        &app,
        Method::GET,
        "/app/v3/api/memberships/team/seats/overview",
        Some("restricted"),
        None,
    )
    .await;
    assert_ok(&overview, "restricted overview");
    {
        let item = &overview.body["data"]["item"];
        assert_eq!(item["organizationId"], json!(ORGANIZATION));
        assert_eq!(item["managementScope"], json!("departments"));
        assert_eq!(item["inScopeSeatsUsed"], json!(2));
        assert_eq!(item["organizationSeatsAvailable"], json!(2));
        // The hint combines an active department policy with the subscription's
        // auto-assign/strict flags; the seed subscription has auto_assign on.
        assert_eq!(item["hasOrganizationPolicy"], json!(true));
        assert_eq!(item["canManagePolicies"], json!(false));
        assert_eq!(item["canExport"], json!(false));
    }

    let mut visible_users = Vec::new();
    for page in [1, 2] {
        let response = send(
            &app,
            Method::GET,
            &format!("/app/v3/api/memberships/team/seats?page={page}&page_size=1"),
            Some("restricted"),
            None,
        )
        .await;
        assert_ok(&response, "restricted seat page");
        let data = &response.body["data"];
        assert_eq!(
            data["items"].as_array().map(Vec::len),
            Some(1),
            "page {page} has one visible row"
        );
        assert_eq!(
            data["pageInfo"]["totalItems"],
            json!("2"),
            "total is counted after management-scope filtering and before pagination"
        );
        assert_eq!(data["pageInfo"]["page"], json!(page));
        assert_eq!(data["pageInfo"]["pageSize"], json!(1));
        assert_eq!(data["pageInfo"]["hasMore"], json!(page == 1));
        for item in data["items"].as_array().expect("items array") {
            let user_id = item["userId"].as_str().expect("userId");
            assert!(
                user_id == "2" || user_id == "4",
                "restricted list leaked an out-of-scope seat row: {item}"
            );
            visible_users.push(user_id.to_owned());
        }
    }
    visible_users.sort();
    assert_eq!(visible_users, vec!["2".to_owned(), "4".to_owned()]);

    // ---- full-organization-only seat administration is denied -----------------
    for (method, uri, body) in [
        (
            Method::GET,
            "/app/v3/api/memberships/team/seat_policies",
            None,
        ),
        (
            Method::GET,
            "/app/v3/api/memberships/team/seat_policies/unmet",
            None,
        ),
        (
            Method::POST,
            "/app/v3/api/memberships/team/seat_policies",
            Some(json!({ "departmentId": "dept-sales", "allocationType": "login" })),
        ),
        (
            Method::PATCH,
            "/app/v3/api/memberships/team/seats/policy",
            Some(json!({ "seatPolicy": "strict", "autoAssignSeat": true })),
        ),
        (
            Method::POST,
            "/app/v3/api/memberships/team/seats/reconcile",
            None,
        ),
        (
            Method::POST,
            "/app/v3/api/memberships/team/seats/allocate",
            None,
        ),
        (
            Method::GET,
            "/app/v3/api/memberships/team/subscription",
            None,
        ),
        (
            Method::POST,
            "/app/v3/api/memberships/team/subscription/bind",
            Some(json!({ "organizationId": ORGANIZATION })),
        ),
        (
            Method::POST,
            "/app/v3/api/memberships/team/seats/export",
            Some(json!({})),
        ),
    ] {
        let response = send(&app, method, uri, Some("restricted"), body).await;
        assert_seat_forbidden(&response, "restricted full-organization operation");
    }

    // ---- restricted role can assign and release an in-scope member ------------
    let assign = send(
        &app,
        Method::POST,
        "/app/v3/api/memberships/team/seats",
        Some("restricted"),
        Some(json!({ "userId": "6" })),
    )
    .await;
    assert_created(&assign, "restricted in-scope seat assignment");
    assert_eq!(
        assign.body["data"]["item"]["userId"],
        json!("6"),
        "assignment response must name the in-scope member"
    );
    let after_assign = send(
        &app,
        Method::GET,
        "/app/v3/api/memberships/team/seats?page=1&page_size=20",
        Some("restricted"),
        None,
    )
    .await;
    assert_ok(&after_assign, "restricted list after assign");
    assert_eq!(
        after_assign.body["data"]["pageInfo"]["totalItems"],
        json!("3"),
        "the in-scope count includes the newly assigned member"
    );
    assert_eq!(
        after_assign.body["data"]["items"]
            .as_array()
            .map(|items| items.iter().any(|item| item["userId"] == json!("6"))),
        Some(true)
    );

    let release = send(
        &app,
        Method::DELETE,
        "/app/v3/api/memberships/team/seats/6",
        Some("restricted"),
        None,
    )
    .await;
    assert_no_content(&release, "restricted in-scope seat release");
    let after_release = send(
        &app,
        Method::GET,
        "/app/v3/api/memberships/team/seats?page=1&page_size=20",
        Some("restricted"),
        None,
    )
    .await;
    assert_ok(&after_release, "restricted list after release");
    assert_eq!(
        after_release.body["data"]["pageInfo"]["totalItems"],
        json!("2")
    );

    // ---- out-of-scope target response == nonexistent target response ----------
    let out_assign = send(
        &app,
        Method::POST,
        "/app/v3/api/memberships/team/seats",
        Some("restricted"),
        Some(json!({ "userId": "3" })),
    )
    .await;
    let missing_assign = send(
        &app,
        Method::POST,
        "/app/v3/api/memberships/team/seats",
        Some("restricted"),
        Some(json!({ "userId": "999999999" })),
    )
    .await;
    assert_eq!(out_assign.status, StatusCode::BAD_REQUEST);
    assert_eq!(missing_assign.status, StatusCode::BAD_REQUEST);
    assert_eq!(
        comparable_problem(&out_assign),
        comparable_problem(&missing_assign),
        "out-of-scope and nonexistent assignment targets must be indistinguishable"
    );
    let out_release = send(
        &app,
        Method::DELETE,
        "/app/v3/api/memberships/team/seats/5",
        Some("restricted"),
        None,
    )
    .await;
    let missing_release = send(
        &app,
        Method::DELETE,
        "/app/v3/api/memberships/team/seats/999999999",
        Some("restricted"),
        None,
    )
    .await;
    assert_eq!(out_release.status, StatusCode::NOT_FOUND);
    assert_eq!(missing_release.status, StatusCode::NOT_FOUND);
    assert_eq!(
        comparable_problem(&out_release),
        comparable_problem(&missing_release),
        "out-of-scope and nonexistent release targets must be indistinguishable"
    );

    // ---- scoped blacklist reads/writes succeed, full-pool details stay hidden -
    let blacklist_before = send(
        &app,
        Method::GET,
        "/app/v3/api/memberships/team/seat_blacklist?page=1&page_size=20",
        Some("restricted"),
        None,
    )
    .await;
    assert_ok(&blacklist_before, "restricted scoped blacklist read");
    let blacklist_users = |response: &HttpResponse| -> Vec<String> {
        response.body["data"]["items"]
            .as_array()
            .expect("blacklist items")
            .iter()
            .map(|item| {
                item["userId"]
                    .as_str()
                    .expect("blacklist userId")
                    .to_owned()
            })
            .collect()
    };
    assert_eq!(
        blacklist_users(&blacklist_before),
        vec!["8".to_owned()],
        "only the in-scope blacklist entry may be disclosed, never out-of-scope user 9"
    );
    assert_eq!(
        blacklist_before.body["data"]["pageInfo"]["totalItems"],
        json!("1")
    );

    let add_blacklist = send(
        &app,
        Method::POST,
        "/app/v3/api/memberships/team/seat_blacklist",
        Some("restricted"),
        Some(json!({ "userId": "7", "reason": "in-scope blacklist test" })),
    )
    .await;
    assert_created(&add_blacklist, "restricted in-scope blacklist add");
    let blacklist_after_add = send(
        &app,
        Method::GET,
        "/app/v3/api/memberships/team/seat_blacklist?page=1&page_size=20",
        Some("restricted"),
        None,
    )
    .await;
    assert_ok(
        &blacklist_after_add,
        "restricted scoped blacklist after add",
    );
    assert_eq!(
        blacklist_users(&blacklist_after_add),
        vec!["7".to_owned(), "8".to_owned()]
    );
    let remove_blacklist = send(
        &app,
        Method::DELETE,
        "/app/v3/api/memberships/team/seat_blacklist/7",
        Some("restricted"),
        None,
    )
    .await;
    assert_no_content(&remove_blacklist, "restricted in-scope blacklist remove");

    // The out-of-scope blacklist row can be addressed by hash/id only through
    // target-scope validation: removal is an idempotent no-op, leaving it active.
    let remove_out_of_scope_blacklist = send(
        &app,
        Method::DELETE,
        "/app/v3/api/memberships/team/seat_blacklist/9",
        Some("restricted"),
        None,
    )
    .await;
    assert_no_content(
        &remove_out_of_scope_blacklist,
        "out-of-scope blacklist removal is an idempotent no-op",
    );
    let out_of_scope_blacklist_state: String = sqlx::query_scalar(
        "SELECT state FROM membership_seat_blacklist
          WHERE tenant_id = '100001' AND subscription_id = 'sub-http-e2e' AND user_id = '9'",
    )
    .fetch_one(&pool)
    .await
    .expect("read the out-of-scope blacklist row");
    assert_eq!(
        out_of_scope_blacklist_state, "active",
        "a restricted caller must not be able to touch an out-of-scope blacklist row"
    );

    // ---- export-only role: independent permission and scoped server CSV -------
    let export = send(
        &app,
        Method::POST,
        "/app/v3/api/memberships/team/seats/export",
        Some("export"),
        Some(json!({})),
    )
    .await;
    assert_ok(&export, "export-only scoped CSV export");
    {
        let item = &export.body["data"]["item"];
        assert_eq!(item["rowCount"], json!(2));
        assert_eq!(item["truncated"], json!(false));
        assert_eq!(item["fileName"], json!("team-seats.csv"));
        let csv = item["csv"].as_str().expect("csv string");
        assert!(
            csv.starts_with("姓名,部门,OneID ID,获取席位方式,分配席位名称,分配时间,当前有效来源\n")
        );
        assert!(
            csv.contains("Member 2"),
            "in-scope user 2 must be in the CSV"
        );
        assert!(
            csv.contains("Member 4"),
            "in-scope suspended user 4 must be in the CSV"
        );
        assert!(csv.contains("one-2") && csv.contains("one-4"));
        assert!(
            !csv.contains("Member 5"),
            "out-of-scope user 5 must not be in the CSV"
        );
        assert!(
            !csv.contains("Member 3"),
            "out-of-scope user 3 must not be in the CSV"
        );
        assert!(
            !csv.contains("Support"),
            "out-of-scope department names must not be in the CSV"
        );
        assert!(
            csv.contains("\"Sales\""),
            "in-scope department name must be projected for an in-scope member: {csv}"
        );
    }
    let export_audit: (i64, String, String, String) = sqlx::query_as(
        "SELECT CAST(operator_id AS BIGINT),
                COALESCE(metadata->>'scopeKind', ''),
                COALESCE(metadata->>'rowCount', ''),
                COALESCE(metadata->>'truncated', '')
           FROM membership_change_log
          WHERE subscription_id = 'sub-http-e2e' AND action = 'seat_export'
          ORDER BY created_at DESC, id DESC
          LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .expect("read the successful export audit row");
    assert_eq!(
        export_audit.0, 202,
        "audit operator is the export principal"
    );
    assert_eq!(export_audit.1, "departments");
    assert_eq!(export_audit.2, "2");
    assert_eq!(export_audit.3, "false");

    let export_denied_operations: Vec<(Method, &str, Option<Value>)> = vec![
        (
            Method::GET,
            "/app/v3/api/memberships/team/seats/overview",
            None,
        ),
        (
            Method::GET,
            "/app/v3/api/memberships/team/seats?page=1&page_size=20",
            None,
        ),
        (
            Method::POST,
            "/app/v3/api/memberships/team/seats",
            Some(json!({ "userId": "7" })),
        ),
        (Method::DELETE, "/app/v3/api/memberships/team/seats/2", None),
        (
            Method::GET,
            "/app/v3/api/memberships/team/seat_policies",
            None,
        ),
        (
            Method::POST,
            "/app/v3/api/memberships/team/seats/reconcile",
            None,
        ),
        (
            Method::PATCH,
            "/app/v3/api/memberships/team/seats/policy",
            Some(json!({ "seatPolicy": "strict", "autoAssignSeat": true })),
        ),
    ];
    for (method, uri, body) in export_denied_operations {
        let response = send(&app, method, uri, Some("export"), body).await;
        assert_seat_forbidden(&response, "export-only denied read/write operation");
    }

    // ---- role / binding removal is effective on the very next HTTP request ---
    let snapshot_before_revocation = seat_rows_snapshot(&pool).await;
    sqlx::query("UPDATE iam_role_binding SET status = 'inactive' WHERE id = 'binding-restricted'")
        .execute(&pool)
        .await
        .expect("remove the restricted role binding");
    let after_binding_removal = send(
        &app,
        Method::GET,
        "/app/v3/api/memberships/team/seats/overview",
        Some("restricted"),
        None,
    )
    .await;
    assert_seat_forbidden(
        &after_binding_removal,
        "restricted overview after binding removal",
    );
    assert_eq!(
        seat_rows_snapshot(&pool).await,
        snapshot_before_revocation,
        "binding removal must not touch seat rows"
    );
    sqlx::query("UPDATE iam_role_binding SET status = 'active' WHERE id = 'binding-restricted'")
        .execute(&pool)
        .await
        .expect("restore the restricted role binding");
    let after_binding_restore = send(
        &app,
        Method::GET,
        "/app/v3/api/memberships/team/seats/overview",
        Some("restricted"),
        None,
    )
    .await;
    assert_ok(
        &after_binding_restore,
        "restricted overview after binding restore",
    );
    sqlx::query("UPDATE iam_role SET status = 'disabled' WHERE id = 'role-restricted'")
        .execute(&pool)
        .await
        .expect("disable the restricted role");
    let after_role_removal = send(
        &app,
        Method::GET,
        "/app/v3/api/memberships/team/seats?page=1&page_size=20",
        Some("restricted"),
        None,
    )
    .await;
    assert_seat_forbidden(&after_role_removal, "restricted list after role removal");
    assert_eq!(
        seat_rows_snapshot(&pool).await,
        snapshot_before_revocation,
        "role removal must not touch seat rows"
    );
    sqlx::query("UPDATE iam_role SET status = 'active' WHERE id = 'role-restricted'")
        .execute(&pool)
        .await
        .expect("restore the restricted role");

    // Export permission is revoked just as immediately (and denial is audited).
    sqlx::query("UPDATE iam_role_binding SET status = 'inactive' WHERE id = 'binding-export'")
        .execute(&pool)
        .await
        .expect("remove the export-only binding");
    let export_after_removal = send(
        &app,
        Method::POST,
        "/app/v3/api/memberships/team/seats/export",
        Some("export"),
        Some(json!({})),
    )
    .await;
    assert_seat_forbidden(&export_after_removal, "export after binding removal");
    let denied_export_audits: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM membership_change_log
          WHERE subscription_id = 'sub-http-e2e' AND action = 'seat_export_failed'
            AND CAST(operator_id AS TEXT) = '202'
            AND metadata->>'failureReason' = 'permission_denied'",
    )
    .fetch_one(&pool)
    .await
    .expect("count denied export audits");
    assert_eq!(denied_export_audits, 1);
    sqlx::query("UPDATE iam_role_binding SET status = 'active' WHERE id = 'binding-export'")
        .execute(&pool)
        .await
        .expect("restore the export-only binding");
    let export_after_restore = send(
        &app,
        Method::POST,
        "/app/v3/api/memberships/team/seats/export",
        Some("export"),
        Some(json!({})),
    )
    .await;
    assert_ok(&export_after_restore, "export after binding restore");

    // ---- generic membership read + IAM application-order permissions grant no
    //      team-seat operation at all ------------------------------------------
    for (method, uri, body) in all_team_seat_operations() {
        let response = send(&app, method.clone(), uri, Some("basic"), body).await;
        assert_seat_forbidden(&response, &format!("basic role denied {method} {uri}"));
    }

    let snapshot_before_finish = seat_rows_snapshot(&pool).await;
    assert_eq!(
        snapshot_before_finish, snapshot_before_revocation,
        "the full denial matrix must not have mutated a seat row"
    );

    // The full-organization standard role still works through the same route,
    // proving the denials above are authorisation rather than a broken fixture.
    let full_overview = send(
        &app,
        Method::GET,
        "/app/v3/api/memberships/team/seats/overview",
        Some("full"),
        None,
    )
    .await;
    assert_ok(
        &full_overview,
        "full-organization org_team_seat_admin overview",
    );
    assert_eq!(
        full_overview.body["data"]["item"]["managementScope"],
        json!("all_organization")
    );
    assert_eq!(
        full_overview.body["data"]["item"]["inScopeSeatsUsed"],
        json!(3)
    );

    // ---- generated app SDK + enterprise-admin service against this real router -
    //
    // `vitest` runs outside this Rust process and reaches the very same router
    // over TCP. It constructs the generated `@sdkwork/membership-app-sdk`
    // client with the Auth/Access token pair and calls the enterprise-admin
    // team-seat service; no mock SDK or raw fetch is involved on that side.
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
        .arg("tests/teamSeatsSdkLiveHttp.live.test.ts")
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
        .env("SDKWORK_MEMBERSHIP_LIVE_EXPORT_AUTH_TOKEN", AUTH_EXPORT)
        .env("SDKWORK_MEMBERSHIP_LIVE_EXPORT_ACCESS_TOKEN", ACCESS_EXPORT)
        .env("SDKWORK_MEMBERSHIP_LIVE_BASIC_AUTH_TOKEN", AUTH_BASIC)
        .env("SDKWORK_MEMBERSHIP_LIVE_BASIC_ACCESS_TOKEN", ACCESS_BASIC)
        .env("SDKWORK_MEMBERSHIP_LIVE_IN_SCOPE_USER", "6")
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

    pool.close().await;
    sqlx::query(sqlx::AssertSqlSafe(format!("DROP SCHEMA {schema} CASCADE")))
        .execute(&admin)
        .await
        .expect("drop the disposable schema");
    admin.close().await;
}
