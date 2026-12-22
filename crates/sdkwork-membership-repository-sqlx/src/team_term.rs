//! Frozen commercial facts for a paid organization team term.
//!
//! The catalog is mutable. A month/day price and a monthly Credits policy are
//! therefore copied from the immutable paid-order snapshot when the term is
//! reserved, and later commercial operations read this row instead of the
//! package.

use chrono::{DateTime, NaiveDateTime, Utc};
use sdkwork_contract_service::CommerceServiceError;
use sqlx::{PgConnection, Row};

/// Commercial facts captured from one paid order line for a team term.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MembershipTeamTermCapture {
    pub order_item_id: String,
    pub requested_at: String,
    pub seat_unit_price_minor: i64,
    pub currency_code: String,
    pub seat_floor: i64,
    pub seat_ceiling: i64,
    pub seat_credit_monthly_amount: Option<i64>,
    pub seat_credit_policy_version: Option<String>,
    pub pricing_source: String,
}

/// Immutable order-owned quote proof supplied when a paid expansion is
/// fulfilled. Membership validates the identity/version and active term; the
/// order owns the quoted amount and formula result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MembershipSeatExpansionQuote {
    pub quote_id: String,
    pub subscription_id: String,
    pub period_id: String,
    pub subscription_version: i64,
    pub term_version: i64,
    pub period_starts_at: String,
    pub period_ends_at: String,
    pub requested_at: String,
    pub valid_until: String,
    pub seat_unit_price_minor: i64,
    pub currency_code: String,
    pub added_seats: i64,
    pub total_time_micros: i64,
    pub remaining_time_micros: i64,
    pub formula_version: String,
    pub quoted_amount_minor: i64,
}

/// Immutable facts stored for one paid membership period.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MembershipTeamTerm {
    pub subscription_id: String,
    pub period_id: String,
    pub version: i64,
    pub period_starts_at: String,
    pub period_ends_at: String,
    pub seat_unit_price_minor: i64,
    pub currency_code: String,
    pub seat_floor: i64,
    pub seat_ceiling: i64,
    pub seat_credit_monthly_amount: Option<i64>,
    pub seat_credit_policy_version: Option<String>,
    pub source_order_id: String,
    pub source_order_line_id: String,
    pub source_requested_at: String,
    pub pricing_source: String,
    pub captured_at: String,
}

/// Membership-owned read contract for the organization's current active paid
/// team term. `term` is absent for legacy terms whose commercial snapshot was
/// never captured; callers must not substitute the mutable catalog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CurrentMembershipTeamTerm {
    pub subscription_id: String,
    pub period_id: String,
    pub subscription_version: i64,
    pub seats_purchased: i64,
    pub seats_allocated: i64,
    pub period_starts_at: String,
    pub period_ends_at: String,
    pub term: Option<MembershipTeamTerm>,
}

fn read_error(operation: &'static str, error: sqlx::Error) -> CommerceServiceError {
    CommerceServiceError::storage(format!("{operation}: {error}"))
}

fn optional_text(row: &sqlx::postgres::PgRow, column: &str) -> Option<String> {
    row.try_get::<Option<String>, _>(column).ok().flatten()
}

fn text(row: &sqlx::postgres::PgRow, column: &str) -> String {
    row.try_get::<String, _>(column).unwrap_or_default()
}

fn integer(row: &sqlx::postgres::PgRow, column: &str) -> i64 {
    row.try_get::<i64, _>(column).unwrap_or(0)
}

/// Reads the current active paid team term under the caller's transaction or
/// connection. The query is time-bounded at `at`; it does not return a grace,
/// pending, expired, future, or superseded period.
pub async fn load_current_team_term(
    connection: &mut PgConnection,
    tenant_id: i64,
    organization_subject_id: &str,
    organization_scope_id: i64,
    at: &str,
) -> Result<Option<CurrentMembershipTeamTerm>, CommerceServiceError> {
    let row = sqlx::query(
        r#"
        SELECT
            ms.id AS subscription_id,
            mp.id AS period_id,
            ms.version AS subscription_version,
            CAST(ms.seats_purchased AS BIGINT) AS seats_purchased,
            (
                SELECT COUNT(*)
                FROM membership_seat_assignment assignment
                WHERE assignment.tenant_id = ms.tenant_id
                  AND assignment.subscription_id = ms.id
                  AND assignment.state IN ('active', 'suspended')
            ) AS seats_allocated,
            TO_CHAR(ms.starts_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"')
                AS subscription_starts_at,
            TO_CHAR(mp.starts_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"')
                AS period_starts_at,
            TO_CHAR(mp.ends_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"')
                AS period_ends_at,
            mt.id AS term_id,
            mt.version AS term_version,
            mt.seat_unit_price_minor,
            mt.currency_code AS term_currency_code,
            CAST(mt.seat_floor AS BIGINT) AS seat_floor,
            CAST(mt.seat_ceiling AS BIGINT) AS seat_ceiling,
            CAST(mt.seat_credit_monthly_amount AS BIGINT) AS seat_credit_monthly_amount,
            mt.seat_credit_policy_version,
            mt.source_order_id,
            mt.source_order_line_id,
            TO_CHAR(mt.source_requested_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"')
                AS source_requested_at,
            mt.pricing_source,
            TO_CHAR(mt.captured_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"')
                AS captured_at
        FROM membership_subscription ms
        JOIN membership_period mp
          ON mp.tenant_id = ms.tenant_id
         AND mp.subscription_id = ms.id
         AND mp.status = 'active'
         AND mp.starts_at <= CAST($4 AS TIMESTAMPTZ)
         AND mp.ends_at > CAST($4 AS TIMESTAMPTZ)
        LEFT JOIN membership_team_term mt
          ON mt.tenant_id = ms.tenant_id
         AND mt.subscription_id = ms.id
         AND mt.period_id = mp.id
        WHERE ms.tenant_id = CAST($1 AS TEXT)
          AND ms.subject_type = 'organization'
          AND ms.organization_binding_status = 'bound'
          AND (
                ms.subject_id = CAST($2 AS TEXT)
                OR ms.organization_id = CAST($3 AS TEXT)
              )
          AND ms.status = 'active'
          AND ms.expires_at > CAST($4 AS TIMESTAMPTZ)
          AND mp.status = 'active'
          AND mp.starts_at <= CAST($4 AS TIMESTAMPTZ)
          AND mp.ends_at > CAST($4 AS TIMESTAMPTZ)
        ORDER BY ms.expires_at DESC, ms.created_at DESC, ms.id DESC
        LIMIT 1
        "#,
    )
    .bind(tenant_id)
    .bind(organization_subject_id.trim())
    .bind(organization_scope_id)
    .bind(at.trim())
    .fetch_optional(&mut *connection)
    .await
    .map_err(|error| read_error("failed to load the current team term", error))?;

    let Some(row) = row else {
        return Ok(None);
    };

    let term = optional_text(&row, "term_id").map(|_| MembershipTeamTerm {
        subscription_id: text(&row, "subscription_id"),
        period_id: text(&row, "period_id"),
        version: integer(&row, "term_version"),
        period_starts_at: text(&row, "period_starts_at"),
        period_ends_at: text(&row, "period_ends_at"),
        seat_unit_price_minor: integer(&row, "seat_unit_price_minor"),
        currency_code: text(&row, "term_currency_code"),
        seat_floor: integer(&row, "seat_floor"),
        seat_ceiling: integer(&row, "seat_ceiling"),
        seat_credit_monthly_amount: row.try_get("seat_credit_monthly_amount").ok().flatten(),
        seat_credit_policy_version: optional_text(&row, "seat_credit_policy_version"),
        source_order_id: text(&row, "source_order_id"),
        source_order_line_id: text(&row, "source_order_line_id"),
        source_requested_at: text(&row, "source_requested_at"),
        pricing_source: text(&row, "pricing_source"),
        captured_at: text(&row, "captured_at"),
    });

    Ok(Some(CurrentMembershipTeamTerm {
        subscription_id: text(&row, "subscription_id"),
        period_id: text(&row, "period_id"),
        subscription_version: integer(&row, "subscription_version"),
        seats_purchased: integer(&row, "seats_purchased"),
        seats_allocated: integer(&row, "seats_allocated"),
        period_starts_at: text(&row, "period_starts_at"),
        period_ends_at: text(&row, "period_ends_at"),
        term,
    }))
}

/// Parses order/PostgreSQL timestamps without losing microseconds. All returned
/// values are UTC instants.
pub fn parse_team_term_timestamp(value: &str) -> Option<DateTime<Utc>> {
    let value = value.trim();
    DateTime::parse_from_rfc3339(value)
        .map(|parsed| parsed.with_timezone(&Utc))
        .ok()
        .or_else(|| {
            sdkwork_utils_rust::parse_datetime(value, None).map(|parsed| parsed.with_timezone(&Utc))
        })
        .or_else(|| {
            NaiveDateTime::parse_from_str(value, "%Y-%m-%d %H:%M:%S%.f")
                .ok()
                .map(|parsed| parsed.and_utc())
        })
}
