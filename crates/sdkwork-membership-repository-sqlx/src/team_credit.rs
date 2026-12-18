//! Durable monthly team-Credits issuance into account-owned Token Bank lots.
//!
//! Membership owns the cycle and posting obligation, never a spendable balance.
//! The posting processor calls `AccountTokenBankLotPort`; account writes the
//! ledger, lot and aggregate balance in one transaction.

use chrono::{Duration, Months, SecondsFormat};
use sdkwork_account_service::{
    AccountTokenBankLotPort, CapTokenBankLotSourceCommand, CapTokenBankLotSourceOutcome,
    ExpireTokenBankLotsCommand, GrantTokenBankLotCommand, GrantTokenBankLotOutcome,
};
use sdkwork_contract_service::{CommerceMoney, CommerceRequestHash, CommerceServiceError};
use sqlx::{PgPool, Postgres, Row, Transaction};

use crate::team_term::parse_team_term_timestamp;
use crate::AppMembershipResult;

pub const MEMBERSHIP_TEAM_CREDIT_SOURCE_TYPE: &str = "team_seat_credit";
const CREDIT_TIMEZONE: &str = "UTC";
const POSTING_CLAIM_LEASE_SECONDS: i64 = 120;
const POSTING_CLAIM_LOCK: &str = "membership-team-credit-posting-claim";
const CYCLE_ENSURE_LOCK: &str = "membership-team-credit-cycle-ensure";

#[derive(Clone, Debug, PartialEq, Eq)]
struct TeamCreditSubscription {
    tenant_id: String,
    subscription_id: String,
    organization_id: String,
    account_organization_id: i64,
    current_period_id: String,
    seats_purchased: i64,
    starts_at: String,
    expires_at: String,
    monthly_rate_per_seat: Option<i64>,
    credit_policy_version: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TeamCreditCycleContext {
    pub tenant_id: String,
    pub organization_id: String,
    pub account_organization_id: i64,
    pub subscription_id: String,
    pub period_id: String,
    pub cycle_id: String,
    pub cycle_key: String,
    pub cycle_start: String,
    pub cycle_end: String,
    pub anchor_at: String,
    pub timezone: String,
    pub seats_basis: i64,
    pub monthly_rate_per_seat: i64,
    pub base_credit_amount: i64,
    pub coverage_ends_at: String,
}

#[derive(Debug, Clone)]
struct TeamCreditPostingWork {
    id: String,
    tenant_id: String,
    account_organization_id: i64,
    subscription_id: String,
    cycle_key: String,
    posting_key: String,
    posting_ref: String,
    amount: i64,
    expires_at: String,
    attempts: i32,
}

#[derive(Debug, Clone)]
struct TeamCreditCapWork {
    id: String,
    tenant_id: String,
    account_organization_id: i64,
    source_id: String,
    target_remaining_amount: i64,
    attempts: i32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TeamCreditProcessOutcome {
    pub cycles_checked: u64,
    pub postings_claimed: u64,
    pub postings_posted: u64,
    pub postings_replayed: u64,
    pub postings_failed: u64,
    pub expired_lot_count: i64,
    pub expired_amount_total: String,
    pub credit_caps_posted: u64,
    pub credit_caps_replayed: u64,
    pub credit_caps_failed: u64,
}

fn credit_error(operation: &'static str, error: sqlx::Error) -> CommerceServiceError {
    CommerceServiceError::storage(format!("{operation}: {error}"))
}

fn text(row: &sqlx::postgres::PgRow, column: &str) -> String {
    row.try_get::<String, _>(column).unwrap_or_default()
}

fn optional_text(row: &sqlx::postgres::PgRow, column: &str) -> Option<String> {
    row.try_get::<Option<String>, _>(column).ok().flatten()
}

fn integer(row: &sqlx::postgres::PgRow, column: &str) -> i64 {
    row.try_get::<i64, _>(column).unwrap_or(0)
}

fn micros_between(start: &str, end: &str) -> Result<i64, CommerceServiceError> {
    let start = parse_team_term_timestamp(start)
        .ok_or_else(|| CommerceServiceError::validation("team credit timestamp is invalid"))?;
    let end = parse_team_term_timestamp(end)
        .ok_or_else(|| CommerceServiceError::validation("team credit timestamp is invalid"))?;
    (end - start)
        .num_microseconds()
        .ok_or_else(|| CommerceServiceError::validation("team credit time span overflows"))
}

/// Returns the month-long cycle containing `at`, anchored at `anchor`. The
/// addition is made from the original anchor for every index, so end-of-month
/// clamping does not permanently drift (Jan 31 -> Feb 28 -> Mar 31).
fn cycle_window(
    anchor_at: &str,
    at: &str,
    timezone: &str,
) -> Result<(String, String, String, String), CommerceServiceError> {
    if timezone.trim() != CREDIT_TIMEZONE {
        return Err(CommerceServiceError::validation(
            "team credit schedule timezone is not supported",
        ));
    }
    let anchor = parse_team_term_timestamp(anchor_at)
        .ok_or_else(|| CommerceServiceError::validation("team credit anchor is invalid"))?
        .naive_utc();
    let at = parse_team_term_timestamp(at)
        .ok_or_else(|| CommerceServiceError::validation("team credit time is invalid"))?;
    if at < anchor.and_utc() {
        return Err(CommerceServiceError::validation(
            "team credit time precedes the subscription anchor",
        ));
    }
    for month_index in 0..2400u32 {
        let Some(start_naive) = anchor.checked_add_months(Months::new(month_index)) else {
            break;
        };
        let start = start_naive.and_utc();
        if at < start {
            return Err(CommerceServiceError::validation(
                "team credit time is outside the anchored monthly schedule",
            ));
        }
        let Some(end_naive) = anchor.checked_add_months(Months::new(month_index + 1)) else {
            break;
        };
        let end = end_naive.and_utc();
        if at < end {
            let format = |value: chrono::DateTime<chrono::Utc>| {
                value.to_rfc3339_opts(SecondsFormat::Micros, true)
            };
            return Ok((
                format(start),
                format(end),
                start.format("%Y-%m").to_string(),
                timezone.trim().to_owned(),
            ));
        }
    }
    Err(CommerceServiceError::validation(
        "team credit time is outside the anchored monthly schedule",
    ))
}

fn expansion_credit_amount(
    added_seats: i64,
    monthly_rate_per_seat: i64,
    remaining_micros: i64,
    cycle_micros: i64,
) -> Result<i64, CommerceServiceError> {
    if added_seats < 1 || monthly_rate_per_seat < 0 || remaining_micros < 0 || cycle_micros <= 0 {
        return Err(CommerceServiceError::validation(
            "team expansion credit inputs are invalid",
        ));
    }
    if remaining_micros == 0 || remaining_micros > cycle_micros {
        return if remaining_micros == 0 {
            Ok(0)
        } else {
            Err(CommerceServiceError::validation(
                "team expansion credit remaining interval exceeds the cycle",
            ))
        };
    }
    let numerator =
        i128::from(added_seats) * i128::from(monthly_rate_per_seat) * i128::from(remaining_micros);
    i64::try_from(numerator / i128::from(cycle_micros))
        .map_err(|_| CommerceServiceError::validation("team expansion credit amount overflows"))
}

fn bounded_posting_key(raw: &str) -> String {
    if raw.len() <= 200 {
        raw.to_owned()
    } else {
        format!(
            "mbrt-credit:{}",
            sdkwork_utils_rust::sha256_hash(raw.as_bytes())
        )
    }
}

fn team_credit_source_id(subscription_id: &str, cycle_key: &str) -> String {
    format!("{subscription_id}:{cycle_key}")
}

fn base_posting_key(subscription_id: &str, cycle_key: &str) -> String {
    bounded_posting_key(&format!("mbrt-credit:{subscription_id}:{cycle_key}:base"))
}

fn expansion_posting_key(subscription_id: &str, cycle_key: &str, order_id: &str) -> String {
    bounded_posting_key(&format!(
        "mbrt-credit:{subscription_id}:{cycle_key}:expand:{order_id}"
    ))
}

fn org_scope(raw_organization_id: &str) -> Option<i64> {
    sdkwork_utils_rust::organization_scope_id(Some(raw_organization_id))
        .and_then(|value| i64::try_from(value).ok())
        .filter(|value| *value > 0)
}

async fn load_team_credit_subscription(
    tx: &mut Transaction<'_, Postgres>,
    tenant_id: i64,
    subscription_id: &str,
    at: &str,
) -> AppMembershipResult<Option<TeamCreditSubscription>> {
    let row = sqlx::query(
        r#"
        SELECT
            ms.tenant_id, ms.id AS subscription_id,
            CASE WHEN ms.subject_id <> '' THEN ms.subject_id ELSE ms.organization_id END
                AS organization_id,
            ms.current_period_id, CAST(ms.seats_purchased AS BIGINT) AS seats_purchased,
            TO_CHAR(ms.starts_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"')
                AS starts_at,
            TO_CHAR(ms.expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"')
                AS expires_at,
            CAST(mt.seat_credit_monthly_amount AS BIGINT) AS seat_credit_monthly_amount,
            mt.seat_credit_policy_version
        FROM membership_subscription ms
        JOIN membership_period mp
          ON mp.tenant_id = ms.tenant_id
         AND mp.subscription_id = ms.id
         AND mp.id = ms.current_period_id
        LEFT JOIN membership_team_term mt
          ON mt.tenant_id = ms.tenant_id
         AND mt.subscription_id = ms.id
         AND mt.period_id = mp.id
        WHERE ms.tenant_id = CAST($1 AS TEXT)
          AND ms.id = $2
          AND ms.subject_type = 'organization'
          AND ms.organization_binding_status = 'bound'
          AND ms.status = 'active'
          AND ms.expires_at > CAST($3 AS TIMESTAMPTZ)
          AND mp.status = 'active'
          AND mp.starts_at <= CAST($3 AS TIMESTAMPTZ)
          AND mp.ends_at > CAST($3 AS TIMESTAMPTZ)
        LIMIT 1
        "#,
    )
    .bind(tenant_id)
    .bind(subscription_id)
    .bind(at)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|error| credit_error("failed to load team credit subscription", error))?;

    let Some(row) = row else {
        return Ok(None);
    };
    let organization_id = text(&row, "organization_id");
    let Some(account_organization_id) = org_scope(&organization_id) else {
        return Ok(None);
    };
    Ok(Some(TeamCreditSubscription {
        tenant_id: text(&row, "tenant_id"),
        subscription_id: text(&row, "subscription_id"),
        organization_id,
        account_organization_id,
        current_period_id: text(&row, "current_period_id"),
        seats_purchased: integer(&row, "seats_purchased").max(0),
        starts_at: text(&row, "starts_at"),
        expires_at: text(&row, "expires_at"),
        monthly_rate_per_seat: row.try_get("seat_credit_monthly_amount").ok().flatten(),
        credit_policy_version: optional_text(&row, "seat_credit_policy_version"),
    }))
}

async fn ensure_credit_schedule(
    tx: &mut Transaction<'_, Postgres>,
    subscription: &TeamCreditSubscription,
    now: &str,
) -> AppMembershipResult<(String, String)> {
    sqlx::query(
        r#"
        INSERT INTO membership_team_credit_schedule
            (id, tenant_id, organization_id, subscription_id, anchor_at, timezone,
             status, created_at, updated_at)
        VALUES
            ($1, CAST($2 AS TEXT), CAST($3 AS TEXT), $4, CAST($5 AS TIMESTAMPTZ),
             $6, 'active', CAST($7 AS TIMESTAMPTZ), CAST($7 AS TIMESTAMPTZ))
        ON CONFLICT (tenant_id, subscription_id) DO NOTHING
        "#,
    )
    .bind(format!(
        "team-credit-schedule:{}:{}",
        subscription.tenant_id, subscription.subscription_id
    ))
    .bind(&subscription.tenant_id)
    .bind(&subscription.organization_id)
    .bind(&subscription.subscription_id)
    .bind(&subscription.starts_at)
    .bind(CREDIT_TIMEZONE)
    .bind(now)
    .execute(&mut **tx)
    .await
    .map_err(|error| credit_error("failed to ensure team credit schedule", error))?;

    let row = sqlx::query(
        r#"
        SELECT
            TO_CHAR(anchor_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"') AS anchor_at,
            timezone
        FROM membership_team_credit_schedule
        WHERE tenant_id = CAST($1 AS TEXT) AND subscription_id = $2
        "#,
    )
    .bind(&subscription.tenant_id)
    .bind(&subscription.subscription_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(|error| credit_error("failed to load team credit schedule", error))?;
    Ok((text(&row, "anchor_at"), text(&row, "timezone")))
}

async fn insert_credit_posting(
    tx: &mut Transaction<'_, Postgres>,
    cycle: &TeamCreditCycleContext,
    kind: &str,
    source_order_id: Option<&str>,
    posting_key: &str,
    amount: i64,
    expires_at: &str,
    now: &str,
) -> AppMembershipResult<bool> {
    if amount <= 0 {
        return Ok(false);
    }
    let id = format!("team-credit-posting:{}", posting_key);
    let inserted = sqlx::query(
        r#"
        INSERT INTO membership_team_credit_posting
            (id, tenant_id, organization_id, account_organization_id, subscription_id,
             cycle_id, cycle_key, posting_key, posting_ref, kind, source_order_id,
             amount, expires_at, status, attempts, next_attempt_at, created_at, updated_at)
        VALUES
            ($1, CAST($2 AS TEXT), CAST($3 AS TEXT), $4, $5, $6, $7, $8, $8, $9,
             $10, $11, CAST($12 AS TIMESTAMPTZ), 'pending', 0,
             CAST($13 AS TIMESTAMPTZ), CAST($13 AS TIMESTAMPTZ), CAST($13 AS TIMESTAMPTZ))
        ON CONFLICT DO NOTHING
        "#,
    )
    .bind(&id)
    .bind(&cycle.tenant_id)
    .bind(&cycle.organization_id)
    .bind(cycle.account_organization_id)
    .bind(&cycle.subscription_id)
    .bind(&cycle.cycle_id)
    .bind(&cycle.cycle_key)
    .bind(posting_key)
    .bind(kind)
    .bind(source_order_id)
    .bind(amount)
    .bind(expires_at)
    .bind(now)
    .execute(&mut **tx)
    .await
    .map_err(|error| credit_error("failed to create team credit posting", error))?;
    Ok(inserted.rows_affected() == 1)
}

/// Creates the current anchored cycle for an active paid team subscription and
/// its monthly base obligation. It is called from activation/bind and the
/// periodic worker. It intentionally considers only the cycle containing
/// `at`; lapsed cycles are never replayed.
pub(crate) async fn ensure_team_credit_cycle_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    tenant_id: i64,
    subscription_id: &str,
    at: &str,
    create_base: bool,
) -> AppMembershipResult<Option<TeamCreditCycleContext>> {
    let Some(subscription) =
        load_team_credit_subscription(tx, tenant_id, subscription_id, at).await?
    else {
        return Ok(None);
    };
    let (Some(monthly_rate), Some(_policy)) = (
        subscription.monthly_rate_per_seat,
        subscription.credit_policy_version.as_ref(),
    ) else {
        return Ok(None);
    };
    let (anchor_at, timezone) = ensure_credit_schedule(tx, &subscription, at).await?;
    let (cycle_start, cycle_end, cycle_key, timezone) = cycle_window(&anchor_at, at, &timezone)?;
    let base_credit_amount = if create_base {
        subscription
            .seats_purchased
            .checked_mul(monthly_rate)
            .ok_or_else(|| CommerceServiceError::validation("team monthly credit overflows"))?
    } else {
        0
    };
    let cycle_id = format!(
        "team-credit-cycle:{}:{}:{}",
        subscription.tenant_id, subscription.subscription_id, cycle_key
    );
    sqlx::query(
        r#"
        INSERT INTO membership_team_credit_cycle
            (id, tenant_id, organization_id, subscription_id, period_id, cycle_key,
             cycle_start, cycle_end, anchor_at, timezone, seats_basis,
             monthly_rate_per_seat, base_credit_amount, status, created_at, updated_at)
        VALUES
            ($1, CAST($2 AS TEXT), CAST($3 AS TEXT), $4, $5, $6,
             CAST($7 AS TIMESTAMPTZ), CAST($8 AS TIMESTAMPTZ), CAST($9 AS TIMESTAMPTZ),
             $10, $11, $12, $13, 'active', CAST($14 AS TIMESTAMPTZ), CAST($14 AS TIMESTAMPTZ))
        ON CONFLICT (tenant_id, subscription_id, cycle_start) DO NOTHING
        "#,
    )
    .bind(&cycle_id)
    .bind(&subscription.tenant_id)
    .bind(&subscription.organization_id)
    .bind(&subscription.subscription_id)
    .bind(&subscription.current_period_id)
    .bind(&cycle_key)
    .bind(&cycle_start)
    .bind(&cycle_end)
    .bind(&anchor_at)
    .bind(&timezone)
    .bind(subscription.seats_purchased)
    .bind(monthly_rate)
    .bind(base_credit_amount)
    .bind(at)
    .execute(&mut **tx)
    .await
    .map_err(|error| credit_error("failed to ensure team credit cycle", error))?;

    let cycle = sqlx::query(
        r#"
        SELECT id, cycle_key,
               TO_CHAR(cycle_start AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"')
                   AS cycle_start,
               TO_CHAR(cycle_end AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"')
                   AS cycle_end,
               TO_CHAR(anchor_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"')
                   AS anchor_at,
               timezone, CAST(seats_basis AS BIGINT) AS seats_basis,
               CAST(monthly_rate_per_seat AS BIGINT) AS monthly_rate_per_seat,
               base_credit_amount
        FROM membership_team_credit_cycle
        WHERE tenant_id = CAST($1 AS TEXT) AND subscription_id = $2 AND cycle_key = $3
        "#,
    )
    .bind(&subscription.tenant_id)
    .bind(&subscription.subscription_id)
    .bind(&cycle_key)
    .fetch_one(&mut **tx)
    .await
    .map_err(|error| credit_error("failed to load team credit cycle", error))?;
    let cycle_start = text(&cycle, "cycle_start");
    let cycle_end = text(&cycle, "cycle_end");
    let stored_base_amount = integer(&cycle, "base_credit_amount");
    let stored_rate = integer(&cycle, "monthly_rate_per_seat");
    let coverage_end = if parse_team_term_timestamp(&subscription.expires_at)
        .zip(parse_team_term_timestamp(&cycle_end))
        .map(|(expires, end)| expires < end)
        .unwrap_or(false)
    {
        subscription.expires_at.clone()
    } else {
        cycle_end.clone()
    };
    let context = TeamCreditCycleContext {
        tenant_id: subscription.tenant_id.clone(),
        organization_id: subscription.organization_id.clone(),
        account_organization_id: subscription.account_organization_id,
        subscription_id: subscription.subscription_id.clone(),
        period_id: subscription.current_period_id.clone(),
        cycle_id: text(&cycle, "id"),
        cycle_key: text(&cycle, "cycle_key"),
        cycle_start,
        cycle_end,
        anchor_at: text(&cycle, "anchor_at"),
        timezone: text(&cycle, "timezone"),
        seats_basis: integer(&cycle, "seats_basis"),
        monthly_rate_per_seat: if stored_rate > 0 {
            stored_rate
        } else {
            monthly_rate
        },
        base_credit_amount: stored_base_amount,
        coverage_ends_at: coverage_end.clone(),
    };
    if create_base && stored_base_amount > 0 {
        insert_credit_posting(
            tx,
            &context,
            "monthly_base",
            None,
            &base_posting_key(&subscription.subscription_id, &cycle_key),
            stored_base_amount,
            &coverage_end,
            at,
        )
        .await?;
    }
    Ok(Some(context))
}

/// Emits one expansion obligation against the cycle containing the immutable
/// quote request time. The Credits use monthly rate × added seats × remaining
/// cycle time, floored to whole Credits. A zero rounded grant is skipped.
pub(crate) async fn record_team_expansion_credit_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    tenant_id: i64,
    subscription_id: &str,
    order_id: &str,
    quote_period_id: &str,
    quote_term_version: i64,
    quote_requested_at: &str,
    quote_period_ends_at: &str,
    added_seats: i64,
    now: &str,
) -> AppMembershipResult<bool> {
    let Some(subscription) =
        load_team_credit_subscription(tx, tenant_id, subscription_id, now).await?
    else {
        return Ok(false);
    };
    let rate_row = sqlx::query(
        r#"
        SELECT seat_credit_monthly_amount
        FROM membership_team_term
        WHERE tenant_id = CAST($1 AS TEXT)
          AND period_id = $2
          AND version = $3
          AND subscription_id = $4
          AND seat_credit_monthly_amount IS NOT NULL
          AND seat_credit_policy_version IS NOT NULL
        "#,
    )
    .bind(&subscription.tenant_id)
    .bind(quote_period_id)
    .bind(quote_term_version)
    .bind(&subscription.subscription_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|error| credit_error("failed to load quoted team credit rate", error))?;
    let Some(rate_row) = rate_row else {
        return Ok(false);
    };
    let monthly_rate = rate_row
        .try_get::<Option<i32>, _>("seat_credit_monthly_amount")
        .ok()
        .flatten()
        .map(i64::from)
        .unwrap_or(0);
    if monthly_rate <= 0 || added_seats < 1 {
        return Ok(false);
    }
    let (anchor_at, timezone) = ensure_credit_schedule(tx, &subscription, now).await?;
    let (cycle_start, cycle_end, cycle_key, timezone) =
        cycle_window(&anchor_at, quote_requested_at, &timezone)?;
    let cycle_id = format!(
        "team-credit-cycle:{}:{}:{}",
        subscription.tenant_id, subscription.subscription_id, cycle_key
    );
    sqlx::query(
        r#"
        INSERT INTO membership_team_credit_cycle
            (id, tenant_id, organization_id, subscription_id, period_id, cycle_key,
             cycle_start, cycle_end, anchor_at, timezone, seats_basis,
             monthly_rate_per_seat, base_credit_amount, status, created_at, updated_at)
        VALUES
            ($1, CAST($2 AS TEXT), CAST($3 AS TEXT), $4, $5, $6,
             CAST($7 AS TIMESTAMPTZ), CAST($8 AS TIMESTAMPTZ), CAST($9 AS TIMESTAMPTZ),
             $10, $11, $12, 0, 'active', CAST($13 AS TIMESTAMPTZ), CAST($13 AS TIMESTAMPTZ))
        ON CONFLICT (tenant_id, subscription_id, cycle_start) DO NOTHING
        "#,
    )
    .bind(&cycle_id)
    .bind(&subscription.tenant_id)
    .bind(&subscription.organization_id)
    .bind(&subscription.subscription_id)
    .bind(quote_period_id)
    .bind(&cycle_key)
    .bind(&cycle_start)
    .bind(&cycle_end)
    .bind(&anchor_at)
    .bind(&timezone)
    .bind(subscription.seats_purchased)
    .bind(monthly_rate)
    .bind(now)
    .execute(&mut **tx)
    .await
    .map_err(|error| credit_error("failed to attach team expansion credit cycle", error))?;
    let cycle = sqlx::query(
        r#"
        SELECT id, cycle_key,
               TO_CHAR(cycle_start AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"')
                   AS cycle_start,
               TO_CHAR(cycle_end AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"')
                   AS cycle_end,
               TO_CHAR(anchor_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"')
                   AS anchor_at,
               timezone, CAST(seats_basis AS BIGINT) AS seats_basis,
               base_credit_amount
        FROM membership_team_credit_cycle
        WHERE tenant_id = CAST($1 AS TEXT) AND subscription_id = $2 AND cycle_key = $3
        "#,
    )
    .bind(&subscription.tenant_id)
    .bind(&subscription.subscription_id)
    .bind(&cycle_key)
    .fetch_one(&mut **tx)
    .await
    .map_err(|error| credit_error("failed to load team expansion credit cycle", error))?;
    let cycle_start = text(&cycle, "cycle_start");
    let cycle_end = text(&cycle, "cycle_end");
    let cycle_micros = micros_between(&cycle_start, &cycle_end)?;
    let remaining_micros = micros_between(quote_requested_at, &cycle_end)?;
    let amount =
        expansion_credit_amount(added_seats, monthly_rate, remaining_micros, cycle_micros)?;
    if amount == 0 {
        return Ok(false);
    }
    let mut coverage_end = subscription.expires_at.clone();
    if let Some(quote_end) = parse_team_term_timestamp(quote_period_ends_at) {
        if quote_end < parse_team_term_timestamp(&coverage_end).unwrap_or(quote_end) {
            coverage_end = quote_period_ends_at.to_owned();
        }
    }
    let expiry = if parse_team_term_timestamp(&coverage_end)
        .zip(parse_team_term_timestamp(&cycle_end))
        .map(|(coverage, end)| coverage < end)
        .unwrap_or(false)
    {
        coverage_end
    } else {
        cycle_end.clone()
    };
    let now_at = parse_team_term_timestamp(now).ok_or_else(|| {
        CommerceServiceError::validation("team credit fulfillment time is invalid")
    })?;
    let expiry_at = parse_team_term_timestamp(&expiry).ok_or_else(|| {
        CommerceServiceError::validation("team expansion credit expiry is invalid")
    })?;
    if expiry_at <= now_at {
        return Ok(false);
    }
    let context = TeamCreditCycleContext {
        tenant_id: subscription.tenant_id,
        organization_id: subscription.organization_id,
        account_organization_id: subscription.account_organization_id,
        subscription_id: subscription.subscription_id,
        period_id: quote_period_id.to_owned(),
        cycle_id: text(&cycle, "id"),
        cycle_key: text(&cycle, "cycle_key"),
        cycle_start,
        cycle_end,
        anchor_at: text(&cycle, "anchor_at"),
        timezone: text(&cycle, "timezone"),
        seats_basis: integer(&cycle, "seats_basis"),
        monthly_rate_per_seat: monthly_rate,
        base_credit_amount: integer(&cycle, "base_credit_amount"),
        coverage_ends_at: expiry.clone(),
    };
    insert_credit_posting(
        tx,
        &context,
        "expansion",
        Some(order_id),
        &expansion_posting_key(&context.subscription_id, &cycle_key, order_id),
        amount,
        &expiry,
        now,
    )
    .await
}

/// Freezes the remaining unused seat-Credit target for a committed shrink.
///
/// The target is the absolute unreserved total of the source-scoped seat
/// Credit pool after the shrink, not a delta. Account applies it only to
/// `cap_eligible` seat lots; purchased top-ups remain outside the pool.
pub(crate) async fn enqueue_team_credit_cap_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    tenant_id: i64,
    subscription_id: &str,
    target_seats: i64,
    accepted_at: &str,
    shrink_id: &str,
) -> AppMembershipResult<Option<String>> {
    let Some(subscription) =
        load_team_credit_subscription(tx, tenant_id, subscription_id, accepted_at).await?
    else {
        return Ok(None);
    };
    let Some(monthly_rate) = subscription.monthly_rate_per_seat else {
        return Ok(None);
    };
    if subscription.credit_policy_version.is_none() {
        return Ok(None);
    }
    let Some(cycle) =
        ensure_team_credit_cycle_in_tx(tx, tenant_id, subscription_id, accepted_at, true).await?
    else {
        return Ok(None);
    };
    let cycle_micros = micros_between(&cycle.cycle_start, &cycle.cycle_end)?;
    let remaining_micros = micros_between(accepted_at, &cycle.cycle_end)?;
    if cycle_micros <= 0 || remaining_micros < 0 || remaining_micros > cycle_micros {
        return Err(CommerceServiceError::validation(
            "team shrink credit remaining cycle interval is invalid",
        ));
    }
    let numerator =
        i128::from(target_seats) * i128::from(monthly_rate) * i128::from(remaining_micros);
    let target_remaining_amount = i64::try_from(numerator / i128::from(cycle_micros))
        .map_err(|_| CommerceServiceError::validation("team shrink credit cap target overflows"))?;
    let cap_id = format!("team-credit-cap:{shrink_id}");
    let source_id = team_credit_source_id(subscription_id, &cycle.cycle_key);
    sqlx::query(
        r#"
        INSERT INTO membership_team_credit_cap_posting
            (id, tenant_id, organization_id, account_organization_id, subscription_id,
             cycle_id, cycle_key, source_type, source_id, shrink_id,
             target_remaining_amount, status, attempts, next_attempt_at,
             created_at, updated_at)
        VALUES
            ($1, CAST($2 AS TEXT), CAST($3 AS TEXT), $4, $5, $6, $7, $8, $9, $10,
             $11, 'pending', 0, CAST($12 AS TIMESTAMPTZ),
             CAST($12 AS TIMESTAMPTZ), CAST($12 AS TIMESTAMPTZ))
        ON CONFLICT (tenant_id, shrink_id) DO NOTHING
        "#,
    )
    .bind(&cap_id)
    .bind(&cycle.tenant_id)
    .bind(&cycle.organization_id)
    .bind(cycle.account_organization_id)
    .bind(&cycle.subscription_id)
    .bind(&cycle.cycle_id)
    .bind(&cycle.cycle_key)
    .bind(MEMBERSHIP_TEAM_CREDIT_SOURCE_TYPE)
    .bind(&source_id)
    .bind(shrink_id)
    .bind(target_remaining_amount)
    .bind(accepted_at)
    .execute(&mut **tx)
    .await
    .map_err(|error| credit_error("failed to enqueue team shrink credit cap", error))?;
    Ok(Some(cap_id))
}

/// Enqueues durable source-scoped caps for every posted team-Credit cycle of a
/// subscription whose purchase was refunded and cancelled.
///
/// The account cap is source-scoped to `team_seat_credit` cycle sources, so
/// only unreserved remaining seat Credits are forfeited: already-used Credits
/// and paid top-ups (other source types) stay untouched. Pending/failed posting
/// obligations are voided, and the schedule/cycles are closed or cancelled so
/// no later worker cycle can issue more Credits for the refunded term. The
/// refund receipt id makes repeated calls idempotent.
pub(crate) async fn enqueue_team_credit_refund_cap_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    tenant_id: i64,
    subscription_id: &str,
    refund_receipt_id: &str,
    refunded_at: &str,
) -> AppMembershipResult<u64> {
    let tenant_text = tenant_id.to_string();
    let row = sqlx::query(
        r#"
        SELECT organization_id
        FROM membership_subscription
        WHERE tenant_id = CAST($1 AS TEXT) AND id = $2
        LIMIT 1
        "#,
    )
    .bind(&tenant_text)
    .bind(subscription_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|error| credit_error("failed to load refunded team credit subscription", error))?;
    let Some(row) = row else {
        return Ok(0);
    };
    let organization_id = text(&row, "organization_id");
    let Some(account_organization_id) = org_scope(&organization_id) else {
        return Ok(0);
    };
    sqlx::query(
        r#"
        UPDATE membership_team_credit_posting
        SET status = 'voided',
            last_error = 'membership_purchase_refunded',
            updated_at = CAST($3 AS TIMESTAMPTZ)
        WHERE tenant_id = CAST($1 AS TEXT)
          AND subscription_id = $2
          AND status IN ('pending', 'failed')
        "#,
    )
    .bind(&tenant_text)
    .bind(subscription_id)
    .bind(refunded_at)
    .execute(&mut **tx)
    .await
    .map_err(|error| credit_error("failed to void refunded team credit postings", error))?;
    sqlx::query(
        r#"
        UPDATE membership_team_credit_schedule
        SET status = 'closed', updated_at = CAST($3 AS TIMESTAMPTZ)
        WHERE tenant_id = CAST($1 AS TEXT)
          AND subscription_id = $2
          AND status <> 'closed'
        "#,
    )
    .bind(&tenant_text)
    .bind(subscription_id)
    .bind(refunded_at)
    .execute(&mut **tx)
    .await
    .map_err(|error| credit_error("failed to close refunded team credit schedule", error))?;
    sqlx::query(
        r#"
        UPDATE membership_team_credit_cycle
        SET status = 'cancelled', updated_at = CAST($3 AS TIMESTAMPTZ)
        WHERE tenant_id = CAST($1 AS TEXT)
          AND subscription_id = $2
          AND status <> 'cancelled'
        "#,
    )
    .bind(&tenant_text)
    .bind(subscription_id)
    .bind(refunded_at)
    .execute(&mut **tx)
    .await
    .map_err(|error| credit_error("failed to cancel refunded team credit cycles", error))?;
    let inserted = sqlx::query(
        r#"
        INSERT INTO membership_team_credit_cap_posting
            (id, tenant_id, organization_id, account_organization_id, subscription_id,
             cycle_id, cycle_key, source_type, source_id, shrink_id, refund_receipt_id,
             target_remaining_amount, status, attempts, next_attempt_at,
             created_at, updated_at)
        SELECT
            'team-credit-refund-cap:' || $4 || ':' || cycle.id,
            cycle.tenant_id, cycle.organization_id, $5, cycle.subscription_id,
            cycle.id, cycle.cycle_key, $6,
            cycle.subscription_id || ':' || cycle.cycle_key, NULL, $4,
            0, 'pending', 0, CAST($7 AS TIMESTAMPTZ),
            CAST($7 AS TIMESTAMPTZ), CAST($7 AS TIMESTAMPTZ)
        FROM membership_team_credit_cycle cycle
        WHERE cycle.tenant_id = CAST($1 AS TEXT)
          AND cycle.subscription_id = $2
          AND EXISTS (
              SELECT 1
              FROM membership_team_credit_posting posting
              WHERE posting.tenant_id = cycle.tenant_id
                AND posting.subscription_id = cycle.subscription_id
                AND posting.cycle_id = cycle.id
                AND posting.status = 'posted'
          )
        ON CONFLICT (tenant_id, refund_receipt_id, cycle_key)
            WHERE refund_receipt_id IS NOT NULL
            DO NOTHING
        "#,
    )
    .bind(&tenant_text)
    .bind(subscription_id)
    .bind(refunded_at)
    .bind(refund_receipt_id)
    .bind(account_organization_id)
    .bind(MEMBERSHIP_TEAM_CREDIT_SOURCE_TYPE)
    .bind(refunded_at)
    .execute(&mut **tx)
    .await
    .map_err(|error| credit_error("failed to enqueue refunded team credit cap", error))?;
    Ok(inserted.rows_affected())
}

/// Worker pre-step: materializes the current cycle and monthly-base obligation
/// for active bound configured subscriptions. It never walks old cycles.
pub async fn ensure_due_team_credit_cycles(
    pool: &PgPool,
    now: &str,
) -> AppMembershipResult<TeamCreditProcessOutcome> {
    let mut tx = pool
        .begin()
        .await
        .map_err(|error| credit_error("failed to begin team credit cycle scan", error))?;
    let lock_key = crate::shared::stable_membership_i64_id(CYCLE_ENSURE_LOCK);
    let locked: bool = sqlx::query_scalar("SELECT pg_try_advisory_xact_lock($1)")
        .bind(lock_key)
        .fetch_one(&mut *tx)
        .await
        .map_err(|error| credit_error("failed to lock team credit cycle scan", error))?;
    if !locked {
        return Ok(TeamCreditProcessOutcome::default());
    }
    let rows = sqlx::query(
        r#"
        SELECT ms.tenant_id, ms.id AS subscription_id
        FROM membership_subscription ms
        JOIN membership_period mp
          ON mp.tenant_id = ms.tenant_id
         AND mp.subscription_id = ms.id
         AND mp.id = ms.current_period_id
        JOIN membership_team_term mt
          ON mt.tenant_id = ms.tenant_id
         AND mt.subscription_id = ms.id
         AND mt.period_id = mp.id
        WHERE ms.subject_type = 'organization'
          AND ms.organization_binding_status = 'bound'
          AND ms.status = 'active'
          AND ms.expires_at > CAST($1 AS TIMESTAMPTZ)
          AND ms.organization_id NOT IN ('', '0')
          AND mp.status = 'active'
          AND mt.seat_credit_monthly_amount IS NOT NULL
          AND mt.seat_credit_policy_version IS NOT NULL
        ORDER BY ms.expires_at ASC, ms.id ASC
        LIMIT 500
        "#,
    )
    .bind(now)
    .fetch_all(&mut *tx)
    .await
    .map_err(|error| credit_error("failed to load configured team credit subscriptions", error))?;
    let mut outcome = TeamCreditProcessOutcome::default();
    for row in rows {
        let tenant = text(&row, "tenant_id")
            .parse::<i64>()
            .map_err(|_| CommerceServiceError::validation("team credit tenant id is invalid"))?;
        let subscription_id = text(&row, "subscription_id");
        if ensure_team_credit_cycle_in_tx(&mut tx, tenant, &subscription_id, now, true)
            .await?
            .is_some()
        {
            outcome.cycles_checked += 1;
        }
    }
    tx.commit()
        .await
        .map_err(|error| credit_error("failed to commit team credit cycle scan", error))?;
    Ok(outcome)
}

async fn claim_due_team_credit_postings(
    pool: &PgPool,
    now: &str,
    limit: i64,
) -> AppMembershipResult<Vec<TeamCreditPostingWork>> {
    let mut tx = pool
        .begin()
        .await
        .map_err(|error| credit_error("failed to begin team credit claim", error))?;
    let lock_key = crate::shared::stable_membership_i64_id(POSTING_CLAIM_LOCK);
    let locked: bool = sqlx::query_scalar("SELECT pg_try_advisory_xact_lock($1)")
        .bind(lock_key)
        .fetch_one(&mut *tx)
        .await
        .map_err(|error| credit_error("failed to lock team credit claims", error))?;
    if !locked {
        return Ok(Vec::new());
    }
    let rows = sqlx::query(
        r#"
        WITH due AS (
            SELECT id
            FROM membership_team_credit_posting
            WHERE status IN ('pending', 'failed')
              AND next_attempt_at <= CAST($1 AS TIMESTAMPTZ)
            ORDER BY created_at ASC, id ASC
            LIMIT $2
            FOR UPDATE SKIP LOCKED
        )
        UPDATE membership_team_credit_posting AS posting
        SET attempts = posting.attempts + 1,
            next_attempt_at = CAST($1 AS TIMESTAMPTZ) + ($3 * INTERVAL '1 second'),
            updated_at = CAST($1 AS TIMESTAMPTZ)
        FROM due
        WHERE posting.id = due.id
        RETURNING
            posting.id, posting.tenant_id, posting.organization_id,
            posting.account_organization_id, posting.subscription_id,
            posting.cycle_id, posting.cycle_key, posting.posting_key,
            posting.posting_ref, posting.kind, posting.source_order_id,
            posting.amount, posting.attempts,
            TO_CHAR(posting.expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"')
                AS expires_at
        "#,
    )
    .bind(now)
    .bind(limit)
    .bind(POSTING_CLAIM_LEASE_SECONDS)
    .fetch_all(&mut *tx)
    .await
    .map_err(|error| credit_error("failed to claim team credit postings", error))?;
    tx.commit()
        .await
        .map_err(|error| credit_error("failed to commit team credit claims", error))?;
    Ok(rows
        .into_iter()
        .map(|row| TeamCreditPostingWork {
            id: text(&row, "id"),
            tenant_id: text(&row, "tenant_id"),
            account_organization_id: integer(&row, "account_organization_id"),
            subscription_id: text(&row, "subscription_id"),
            cycle_key: text(&row, "cycle_key"),
            posting_key: text(&row, "posting_key"),
            posting_ref: text(&row, "posting_ref"),
            amount: integer(&row, "amount"),
            expires_at: text(&row, "expires_at"),
            attempts: row.try_get::<i32, _>("attempts").unwrap_or(0),
        })
        .collect())
}

fn request_hash(payload: &str) -> CommerceRequestHash {
    CommerceRequestHash::new(&sdkwork_utils_rust::sha256_hash(payload.as_bytes()))
        .expect("sha256 digest is a valid commerce request hash")
}

fn grant_command(work: &TeamCreditPostingWork) -> AppMembershipResult<GrantTokenBankLotCommand> {
    let amount = CommerceMoney::new(&work.amount.to_string()).map_err(|message| {
        CommerceServiceError::validation(format!("team credit amount is invalid: {message}"))
    })?;
    let organization = work.account_organization_id.to_string();
    let transaction_no = format!(
        "mbrt:{}",
        &sdkwork_utils_rust::sha256_hash(work.posting_key.as_bytes())[..32]
    );
    let request_no = format!("mbrt-req:{transaction_no}");
    let source_id = team_credit_source_id(&work.subscription_id, &work.cycle_key);
    let command = GrantTokenBankLotCommand::new(
        &work.tenant_id,
        Some(&organization),
        "",
        &organization,
        amount,
        MEMBERSHIP_TEAM_CREDIT_SOURCE_TYPE,
        &source_id,
        &work.posting_ref,
        Some(&work.expires_at),
        &transaction_no,
        &request_no,
        &work.posting_key,
    )?;
    Ok(command
        .with_cap_eligible(true)
        .with_account_subject("ORGANIZATION", "GENERAL"))
}

fn grant_hash(command: &GrantTokenBankLotCommand) -> CommerceRequestHash {
    request_hash(&format!(
        "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
        command.tenant_id,
        command.organization_id.as_deref().unwrap_or_default(),
        command.account_id,
        command.owner_user_id,
        command.owner_type.as_deref().unwrap_or_default(),
        command.account_purpose.as_deref().unwrap_or_default(),
        command.amount.as_str(),
        command.source_type,
        command.source_id,
        command.posting_ref,
        command.expires_at.as_deref().unwrap_or_default(),
        command.cap_eligible,
        command.business_type,
        command.transaction_no,
        command.idempotency_key,
    ))
}

fn expire_hash(command: &ExpireTokenBankLotsCommand) -> CommerceRequestHash {
    request_hash(&format!(
        "{}|{}|{}|{}|{}|{}",
        command.tenant_id,
        command.organization_id.as_deref().unwrap_or_default(),
        command.owner_user_id.as_deref().unwrap_or_default(),
        command.account_id.as_deref().unwrap_or_default(),
        command.request_no,
        command.idempotency_key,
    ))
}

async fn mark_team_credit_posted(
    pool: &PgPool,
    work: &TeamCreditPostingWork,
    outcome: &GrantTokenBankLotOutcome,
    now: &str,
) -> AppMembershipResult<()> {
    let receipt = &outcome.receipt;
    let receipt_json = serde_json::json!({
        "replayed": outcome.replayed,
        "postingId": receipt.posting_id,
        "postingUuid": receipt.posting_uuid,
        "postingRef": receipt.posting_ref,
        "lotId": receipt.lot_id,
        "lotUuid": receipt.lot_uuid,
        "accountId": receipt.account_id,
        "ledgerEntryId": receipt.ledger_entry_id,
        "ledgerEntryUuid": receipt.ledger_entry_uuid,
        "grantedAmount": receipt.granted_amount,
        "remainingAfter": receipt.remaining_after,
        "reservedAfter": receipt.reserved_after,
    });
    sqlx::query(
        r#"
        UPDATE membership_team_credit_posting
        SET status = 'posted',
            last_error = NULL,
            account_id = $3,
            account_posting_id = $4,
            account_posting_uuid = $5,
            account_lot_id = $6,
            account_lot_uuid = $7,
            account_ledger_entry_id = $8,
            account_ledger_entry_uuid = $9,
            account_receipt_json = CAST($10 AS JSONB),
            posted_at = CAST($11 AS TIMESTAMPTZ),
            next_attempt_at = CAST($11 AS TIMESTAMPTZ),
            updated_at = CAST($11 AS TIMESTAMPTZ)
        WHERE tenant_id = CAST($1 AS TEXT)
          AND id = $2
          AND status IN ('pending', 'failed')
        "#,
    )
    .bind(&work.tenant_id)
    .bind(&work.id)
    .bind(&receipt.account_id)
    .bind(&receipt.posting_id)
    .bind(&receipt.posting_uuid)
    .bind(&receipt.lot_id)
    .bind(&receipt.lot_uuid)
    .bind(&receipt.ledger_entry_id)
    .bind(&receipt.ledger_entry_uuid)
    .bind(receipt_json.to_string())
    .bind(now)
    .execute(pool)
    .await
    .map_err(|error| credit_error("failed to persist team credit posting receipt", error))?;
    Ok(())
}

async fn mark_team_credit_failed(
    pool: &PgPool,
    work: &TeamCreditPostingWork,
    error: &CommerceServiceError,
    now: &str,
) -> AppMembershipResult<()> {
    let backoff = 30i64.saturating_mul(1i64 << work.attempts.clamp(0, 7));
    let now_at = parse_team_term_timestamp(now)
        .ok_or_else(|| CommerceServiceError::validation("team credit retry time is invalid"))?;
    let next_attempt = (now_at + Duration::seconds(backoff.min(3600)))
        .to_rfc3339_opts(SecondsFormat::Micros, true);
    let message: String = error.message().chars().take(1000).collect();
    sqlx::query(
        r#"
        UPDATE membership_team_credit_posting
        SET status = 'failed',
            last_error = $3,
            next_attempt_at = CAST($4 AS TIMESTAMPTZ),
            updated_at = CAST($5 AS TIMESTAMPTZ)
        WHERE tenant_id = CAST($1 AS TEXT)
          AND id = $2
          AND status IN ('pending', 'failed')
        "#,
    )
    .bind(&work.tenant_id)
    .bind(&work.id)
    .bind(message)
    .bind(next_attempt)
    .bind(now)
    .execute(pool)
    .await
    .map_err(|error| credit_error("failed to persist team credit posting failure", error))?;
    Ok(())
}

async fn expire_due_team_credit_lots(
    pool: &PgPool,
    account_port: &dyn AccountTokenBankLotPort,
    now: &str,
) -> AppMembershipResult<(i64, String)> {
    let organizations = sqlx::query(
        r#"
        SELECT tenant_id, account_organization_id,
               MIN(id) FILTER (WHERE expiry_processed_at IS NULL) AS first_unprocessed_id
        FROM membership_team_credit_posting
        WHERE status = 'posted'
          AND expires_at <= CAST($1 AS TIMESTAMPTZ)
          AND expiry_processed_at IS NULL
        GROUP BY tenant_id, account_organization_id
        ORDER BY tenant_id, account_organization_id
        LIMIT 200
        "#,
    )
    .bind(now)
    .fetch_all(pool)
    .await
    .map_err(|error| credit_error("failed to load due team credit lot expiry owners", error))?;
    let mut lots = 0i64;
    let mut amount = 0i128;
    for row in organizations {
        let tenant = text(&row, "tenant_id");
        let organization_id = integer(&row, "account_organization_id");
        let organization = organization_id.to_string();
        let expire_key = format!(
            "mbrt-expire:{tenant}:{organization}:{}",
            text(&row, "first_unprocessed_id")
        );
        let command = ExpireTokenBankLotsCommand::new(
            &tenant,
            Some(&organization),
            Some(&organization),
            None,
            &expire_key,
            &expire_key,
        )?;
        let hash = expire_hash(&command);
        let outcome = account_port.expire_token_bank_lots(command, hash).await?;
        sqlx::query(
            r#"
            UPDATE membership_team_credit_posting
            SET expiry_processed_at = CAST($3 AS TIMESTAMPTZ),
                updated_at = CAST($3 AS TIMESTAMPTZ)
            WHERE tenant_id = CAST($1 AS TEXT)
              AND account_organization_id = $2
              AND status = 'posted'
              AND expires_at <= CAST($3 AS TIMESTAMPTZ)
              AND expiry_processed_at IS NULL
            "#,
        )
        .bind(&tenant)
        .bind(organization_id)
        .bind(now)
        .execute(pool)
        .await
        .map_err(|error| credit_error("failed to record team credit expiry claim", error))?;
        lots += outcome.expired_lot_count;
        amount += outcome.expired_amount_total.parse::<i128>().unwrap_or(0);
    }
    Ok((lots, amount.to_string()))
}

async fn claim_due_team_credit_caps(
    pool: &PgPool,
    now: &str,
    limit: i64,
) -> AppMembershipResult<Vec<TeamCreditCapWork>> {
    let mut tx = pool
        .begin()
        .await
        .map_err(|error| credit_error("failed to begin team credit cap claim", error))?;
    let lock_key = crate::shared::stable_membership_i64_id("membership-team-credit-cap-claim");
    let locked: bool = sqlx::query_scalar("SELECT pg_try_advisory_xact_lock($1)")
        .bind(lock_key)
        .fetch_one(&mut *tx)
        .await
        .map_err(|error| credit_error("failed to lock team credit cap claims", error))?;
    if !locked {
        return Ok(Vec::new());
    }
    let rows = sqlx::query(
        r#"
        WITH due AS (
            SELECT id
            FROM membership_team_credit_cap_posting
            WHERE status IN ('pending', 'failed')
              AND next_attempt_at <= CAST($1 AS TIMESTAMPTZ)
            ORDER BY created_at ASC, id ASC
            LIMIT $2
            FOR UPDATE SKIP LOCKED
        )
        UPDATE membership_team_credit_cap_posting AS posting
        SET attempts = posting.attempts + 1,
            next_attempt_at = CAST($1 AS TIMESTAMPTZ) + ($3 * INTERVAL '1 second'),
            updated_at = CAST($1 AS TIMESTAMPTZ)
        FROM due
        WHERE posting.id = due.id
        RETURNING posting.id, posting.tenant_id, posting.account_organization_id,
                  posting.source_id, posting.target_remaining_amount, posting.attempts
        "#,
    )
    .bind(now)
    .bind(limit)
    .bind(POSTING_CLAIM_LEASE_SECONDS)
    .fetch_all(&mut *tx)
    .await
    .map_err(|error| credit_error("failed to claim team credit caps", error))?;
    tx.commit()
        .await
        .map_err(|error| credit_error("failed to commit team credit cap claims", error))?;
    Ok(rows
        .into_iter()
        .map(|row| TeamCreditCapWork {
            id: text(&row, "id"),
            tenant_id: text(&row, "tenant_id"),
            account_organization_id: integer(&row, "account_organization_id"),
            source_id: text(&row, "source_id"),
            target_remaining_amount: integer(&row, "target_remaining_amount"),
            attempts: row.try_get::<i32, _>("attempts").unwrap_or(0),
        })
        .collect())
}

fn cap_hash(command: &CapTokenBankLotSourceCommand) -> CommerceRequestHash {
    request_hash(&format!(
        "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
        command.tenant_id,
        command.organization_id.as_deref().unwrap_or_default(),
        command.account_id,
        command.owner_user_id,
        command.owner_type.as_deref().unwrap_or_default(),
        command.account_purpose.as_deref().unwrap_or_default(),
        command.source_type,
        command.source_id,
        command.target_remaining_amount.as_str(),
        command.request_no,
        command.idempotency_key,
    ))
}

async fn mark_team_credit_cap_outcome(
    pool: &PgPool,
    work: &TeamCreditCapWork,
    outcome: Option<&CapTokenBankLotSourceOutcome>,
    no_eligible_lots: bool,
    now: &str,
) -> AppMembershipResult<()> {
    let receipt = outcome.map(|value| {
        serde_json::json!({
            "accepted": value.accepted,
            "replayed": value.replayed,
            "sourceType": value.source_type,
            "sourceId": value.source_id,
            "previousRemainingTotal": value.previous_remaining_total,
            "targetRemainingAmount": value.target_remaining_amount,
            "remainingTotal": value.remaining_total,
            "forfeitedAmount": value.forfeited_amount,
            "ledgerEntryId": value.ledger_entry_id,
            "affectedLots": value.affected_lots.iter().map(|lot| serde_json::json!({
                "lotId": lot.lot_id,
                "lotUuid": lot.lot_uuid,
                "forfeitedAmount": lot.forfeited_amount,
                "remainingAfter": lot.remaining_after,
                "reservedAfter": lot.reserved_after,
            })).collect::<Vec<_>>(),
        })
    });
    let receipt = receipt.unwrap_or_else(|| {
        serde_json::json!({
            "accepted": false,
            "noEligibleSeatLots": no_eligible_lots,
        })
    });
    sqlx::query(
        r#"
        UPDATE membership_team_credit_cap_posting
        SET status = 'posted',
            last_error = NULL,
            account_receipt_json = CAST($3 AS JSONB),
            account_ledger_entry_id = $4,
            account_ledger_entry_uuid = $5,
            posted_at = CAST($6 AS TIMESTAMPTZ),
            next_attempt_at = CAST($6 AS TIMESTAMPTZ),
            updated_at = CAST($6 AS TIMESTAMPTZ)
        WHERE tenant_id = CAST($1 AS TEXT)
          AND id = $2
          AND status IN ('pending', 'failed')
        "#,
    )
    .bind(&work.tenant_id)
    .bind(&work.id)
    .bind(receipt.to_string())
    .bind(outcome.and_then(|value| value.ledger_entry_id.as_deref()))
    .bind(outcome.and_then(|value| value.ledger_entry_uuid.as_deref()))
    .bind(now)
    .execute(pool)
    .await
    .map_err(|error| credit_error("failed to persist team credit cap receipt", error))?;
    Ok(())
}

async fn mark_team_credit_cap_failed(
    pool: &PgPool,
    work: &TeamCreditCapWork,
    error: &CommerceServiceError,
    now: &str,
) -> AppMembershipResult<()> {
    let backoff = 30i64.saturating_mul(1i64 << work.attempts.clamp(0, 7));
    let now_at = parse_team_term_timestamp(now)
        .ok_or_else(|| CommerceServiceError::validation("team credit cap retry time is invalid"))?;
    let next_attempt = (now_at + Duration::seconds(backoff.min(3600)))
        .to_rfc3339_opts(SecondsFormat::Micros, true);
    let message: String = error.message().chars().take(1000).collect();
    sqlx::query(
        r#"
        UPDATE membership_team_credit_cap_posting
        SET status = 'failed',
            last_error = $3,
            next_attempt_at = CAST($4 AS TIMESTAMPTZ),
            updated_at = CAST($5 AS TIMESTAMPTZ)
        WHERE tenant_id = CAST($1 AS TEXT)
          AND id = $2
          AND status IN ('pending', 'failed')
        "#,
    )
    .bind(&work.tenant_id)
    .bind(&work.id)
    .bind(message)
    .bind(next_attempt)
    .bind(now)
    .execute(pool)
    .await
    .map_err(|error| credit_error("failed to persist team credit cap failure", error))?;
    Ok(())
}

async fn process_due_team_credit_caps(
    pool: &PgPool,
    account_port: &dyn AccountTokenBankLotPort,
    now: &str,
    limit: i64,
    outcome: &mut TeamCreditProcessOutcome,
) -> AppMembershipResult<()> {
    for _ in 0..20 {
        let work = claim_due_team_credit_caps(pool, now, limit).await?;
        if work.is_empty() {
            break;
        }
        let exhausted = work.len() < usize::try_from(limit).unwrap_or(usize::MAX);
        for item in work {
            let organization = item.account_organization_id.to_string();
            let money = CommerceMoney::new(&item.target_remaining_amount.to_string()).map_err(
                |message| {
                    CommerceServiceError::validation(format!(
                        "team credit cap target is invalid: {message}"
                    ))
                },
            )?;
            let cap_key = format!("mbrt-cap:{}", item.id);
            let command = CapTokenBankLotSourceCommand::new(
                &item.tenant_id,
                Some(&organization),
                "",
                &organization,
                MEMBERSHIP_TEAM_CREDIT_SOURCE_TYPE,
                &item.source_id,
                money,
                &cap_key,
                &cap_key,
            )?
            .with_account_subject("ORGANIZATION", "GENERAL");
            let hash = cap_hash(&command);
            match account_port.cap_token_bank_lot_source(command, hash).await {
                Ok(result) => {
                    outcome.credit_caps_posted += 1;
                    if result.replayed {
                        outcome.credit_caps_replayed += 1;
                    }
                    mark_team_credit_cap_outcome(pool, &item, Some(&result), false, now).await?;
                }
                Err(error) => {
                    outcome.credit_caps_failed += 1;
                    mark_team_credit_cap_failed(pool, &item, &error, now).await?;
                }
            }
        }
        if exhausted {
            break;
        }
    }
    Ok(())
}

/// Claims pending/failed obligations under a short advisory lock and lease,
/// grants each through account's Token Bank lot port, and persists the receipt
/// or retry state. Account idempotency makes a crash after commit replay-safe.
pub async fn process_due_team_credit_postings(
    pool: &PgPool,
    account_port: &dyn AccountTokenBankLotPort,
    now: &str,
    batch_limit: i64,
) -> AppMembershipResult<TeamCreditProcessOutcome> {
    let mut outcome = ensure_due_team_credit_cycles(pool, now).await?;
    let limit = batch_limit.clamp(1, 200);
    for _ in 0..20 {
        let work = claim_due_team_credit_postings(pool, now, limit).await?;
        if work.is_empty() {
            break;
        }
        let exhausted = work.len() < usize::try_from(limit).unwrap_or(usize::MAX);
        for item in work {
            outcome.postings_claimed += 1;
            let command = grant_command(&item)?;
            let hash = grant_hash(&command);
            match account_port.grant_token_bank_lot(command, hash).await {
                Ok(receipt) => {
                    outcome.postings_posted += 1;
                    if receipt.replayed {
                        outcome.postings_replayed += 1;
                    }
                    mark_team_credit_posted(pool, &item, &receipt, now).await?;
                }
                Err(error) => {
                    outcome.postings_failed += 1;
                    mark_team_credit_failed(pool, &item, &error, now).await?;
                }
            }
        }
        if exhausted {
            break;
        }
    }
    process_due_team_credit_caps(pool, account_port, now, limit, &mut outcome).await?;
    let (expired_lot_count, expired_amount_total) =
        expire_due_team_credit_lots(pool, account_port, now).await?;
    outcome.expired_lot_count = expired_lot_count;
    outcome.expired_amount_total = expired_amount_total;
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::{cycle_window, expansion_credit_amount};

    #[test]
    fn anchored_cycles_clamp_end_of_month_without_drifting() {
        let (start, end, key, timezone) = cycle_window(
            "2026-01-31T12:00:00.000000Z",
            "2026-02-28T13:00:00.000000Z",
            "UTC",
        )
        .expect("February cycle");
        assert_eq!(start, "2026-02-28T12:00:00.000000Z");
        assert_eq!(end, "2026-03-31T12:00:00.000000Z");
        assert_eq!(key, "2026-02");
        assert_eq!(timezone, "UTC");

        let (start, end, key, _) = cycle_window(
            "2026-01-31T12:00:00.000000Z",
            "2026-03-31T11:59:59.999999Z",
            "UTC",
        )
        .expect("March cycle");
        assert_eq!(start, "2026-02-28T12:00:00.000000Z");
        assert_eq!(end, "2026-03-31T12:00:00.000000Z");
        assert_eq!(key, "2026-02");
        let (start, _, key, _) = cycle_window(
            "2026-01-31T12:00:00.000000Z",
            "2026-03-31T12:00:00.000000Z",
            "UTC",
        )
        .expect("April cycle");
        assert_eq!(start, "2026-03-31T12:00:00.000000Z");
        assert_eq!(key, "2026-03");
    }

    #[test]
    fn expansion_credit_uses_remaining_microseconds_and_floors() {
        let total = 29 * 86_400 * 1_000_000i64;
        let remaining = 10 * 86_400 * 1_000_000i64 + 123_456;
        assert_eq!(
            expansion_credit_amount(3, 2_000, remaining, total).unwrap(),
            2_068
        );
        assert_eq!(expansion_credit_amount(1, 1, 1, total).unwrap(), 0);
    }
}
