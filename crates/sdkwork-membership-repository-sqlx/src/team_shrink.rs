//! Immediate, irreversible organization team-seat shrink.
//!
//! Shrinking lowers the licensed capacity; it never releases, recycles, or
//! rewrites existing seat assignments. The same transaction records the
//! immutable shrink receipt and a durable account-Credit cap obligation.

use sdkwork_contract_service::CommerceServiceError;
use sdkwork_iam_directory_repository_sqlx::{organization_capability, IamOrganizationDirectory};
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, Postgres, Row, Transaction};

use crate::postgres::{insert_seat_change_log, require_full_organization_team_seat_scope};
use crate::team_term::parse_team_term_timestamp;
use crate::{AppMembershipResult, AppMembershipTeamScope};

const SHRINK_LOCK_PREFIX: &str = "membership-team-seat:";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TeamSubscriptionShrinkCommand {
    pub scope: AppMembershipTeamScope,
    pub subscription_id: String,
    pub expected_version: i64,
    pub target_seats: i64,
    pub idempotency_key: String,
    pub accepted_at: String,
    /// Order-owned handling reference (the frozen shrink request) authorizing
    /// the future paid-period handling below. Required when `future_periods`
    /// is not empty so the refund obligation and the shrink receipt share one
    /// durable identity.
    pub handling_ref: Option<String>,
    /// Every paid future period the caller has already frozen refund evidence
    /// for. Membership confirms the exact period/order/target set and records
    /// it in the same immutable receipt as the subscription shrink.
    pub future_periods: Vec<TeamSubscriptionShrinkFuturePeriod>,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamSubscriptionShrinkFuturePeriod {
    pub period_id: String,
    pub source_order_id: String,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub target_seats: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamSubscriptionShrinkOutcome {
    pub shrink_id: Option<String>,
    pub subscription_id: String,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub previous_seats: i64,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub occupied_seats: i64,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub floor_seats: i64,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub target_seats: i64,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub version: i64,
    pub accepted_at: String,
    pub replayed: bool,
    pub no_op: bool,
    pub credit_cap_posting_id: Option<String>,
    /// Echo of the authorized order handling reference, when future paid
    /// periods were handled in the same receipt.
    pub handling_ref: Option<String>,
    /// Future paid periods updated by this receipt. Empty for a single-period
    /// subscription or an equal-target no-op.
    pub future_periods: Vec<TeamSubscriptionShrinkFuturePeriod>,
}

fn text(row: &sqlx::postgres::PgRow, column: &str) -> String {
    row.try_get::<String, _>(column).unwrap_or_default()
}

fn integer(row: &sqlx::postgres::PgRow, column: &str) -> i64 {
    row.try_get::<i64, _>(column).unwrap_or(0)
}

fn shrink_fingerprint(command: &TeamSubscriptionShrinkCommand) -> String {
    let mut future = command
        .future_periods
        .iter()
        .map(|period| {
            format!(
                "{}:{}:{}",
                period.period_id.trim(),
                period.source_order_id.trim(),
                period.target_seats
            )
        })
        .collect::<Vec<_>>();
    future.sort();
    sdkwork_utils_rust::sha256_hash(
        format!(
            "{}|{}|{}|{}|{}|{}|{}",
            command.scope.tenant_id.trim(),
            command.scope.organization_id.trim(),
            command.subscription_id.trim(),
            command.expected_version,
            command.target_seats,
            command.handling_ref.as_deref().unwrap_or("").trim(),
            future.join(",")
        )
        .as_bytes(),
    )
}

fn validate_shrink_command(command: &TeamSubscriptionShrinkCommand) -> AppMembershipResult<()> {
    if command.scope.tenant_id.trim().is_empty()
        || command.scope.organization_id.trim().is_empty()
        || command.scope.organization_id.trim() == "0"
        || command.scope.user_id.trim().is_empty()
    {
        return Err(CommerceServiceError::conflict(
            "team_seat_shrink_organization_scope_required: a bound organization team scope is required",
        ));
    }
    if command.subscription_id.trim().is_empty()
        || command.idempotency_key.trim().is_empty()
        || command.idempotency_key.chars().count() > 200
    {
        return Err(CommerceServiceError::validation(
            "team seat shrink requires subscriptionId and a bounded idempotencyKey",
        ));
    }
    if command.expected_version < 0 || command.target_seats < 1 {
        return Err(CommerceServiceError::validation(
            "team seat shrink expectedVersion and targetSeats are invalid",
        ));
    }
    if parse_team_term_timestamp(&command.accepted_at).is_none() {
        return Err(CommerceServiceError::validation(
            "team seat shrink accepted_at is invalid",
        ));
    }
    if let Some(handling_ref) = command.handling_ref.as_deref() {
        if handling_ref.trim().is_empty() || handling_ref.chars().count() > 200 {
            return Err(CommerceServiceError::validation(
                "team seat shrink handlingRef must be a non-empty bounded reference",
            ));
        }
    }
    if !command.future_periods.is_empty() && command.handling_ref.is_none() {
        return Err(CommerceServiceError::validation(
            "team seat shrink future period handling requires a handlingRef",
        ));
    }
    let mut seen = std::collections::BTreeSet::new();
    for period in &command.future_periods {
        if period.period_id.trim().is_empty()
            || period.source_order_id.trim().is_empty()
            || period.target_seats != command.target_seats
        {
            return Err(CommerceServiceError::validation(
                "team seat shrink future period requires periodId, sourceOrderId and the command targetSeats",
            ));
        }
        if !seen.insert(period.period_id.trim().to_owned()) {
            return Err(CommerceServiceError::validation(
                "team seat shrink future periods must be unique",
            ));
        }
    }
    Ok(())
}

async fn load_shrink_receipt(
    tx: &mut Transaction<'_, Postgres>,
    command: &TeamSubscriptionShrinkCommand,
    fingerprint: &str,
) -> AppMembershipResult<Option<TeamSubscriptionShrinkOutcome>> {
    let row = sqlx::query(
        r#"
        SELECT
            shrink.id AS shrink_id,
            shrink.subscription_id, shrink.previous_seats, shrink.occupied_seats,
            shrink.floor_seats, shrink.target_seats, shrink.expected_version,
            shrink.request_fingerprint,
            TO_CHAR(shrink.accepted_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"')
                AS accepted_at,
            (
                SELECT cap.id FROM membership_team_credit_cap_posting cap
                WHERE cap.tenant_id = shrink.tenant_id AND cap.shrink_id = shrink.id
                LIMIT 1
            ) AS credit_cap_posting_id
        FROM membership_team_seat_shrink shrink
        WHERE shrink.tenant_id = CAST($1 AS TEXT)
          AND shrink.organization_id = CAST($2 AS TEXT)
          AND shrink.idempotency_key = $3
        LIMIT 1
        "#,
    )
    .bind(command.scope.tenant_id.trim())
    .bind(command.scope.organization_id.trim())
    .bind(command.idempotency_key.trim())
    .fetch_optional(&mut **tx)
    .await
    .map_err(|error| {
        CommerceServiceError::storage(format!("failed to load team shrink receipt: {error}"))
    })?;
    let Some(row) = row else {
        return Ok(None);
    };
    if text(&row, "request_fingerprint") != fingerprint {
        return Err(CommerceServiceError::conflict(
            "team_seat_shrink_idempotency_conflict: the idempotency key was used for a different shrink request",
        ));
    }
    let (handling_ref, future_periods) =
        load_handled_future_periods(tx, &text(&row, "shrink_id")).await?;
    Ok(Some(TeamSubscriptionShrinkOutcome {
        shrink_id: Some(text(&row, "shrink_id")),
        subscription_id: text(&row, "subscription_id"),
        previous_seats: integer(&row, "previous_seats"),
        occupied_seats: integer(&row, "occupied_seats"),
        floor_seats: integer(&row, "floor_seats"),
        target_seats: integer(&row, "target_seats"),
        version: integer(&row, "expected_version") + 1,
        accepted_at: text(&row, "accepted_at"),
        replayed: true,
        no_op: false,
        credit_cap_posting_id: row
            .try_get::<Option<String>, _>("credit_cap_posting_id")
            .ok()
            .flatten(),
        handling_ref,
        future_periods,
    }))
}

/// Reads the immutable future-period handling rows recorded with one shrink
/// receipt. A replay must return the same confirmation the first call made.
async fn load_handled_future_periods(
    tx: &mut Transaction<'_, Postgres>,
    shrink_id: &str,
) -> AppMembershipResult<(Option<String>, Vec<TeamSubscriptionShrinkFuturePeriod>)> {
    let rows = sqlx::query(
        r#"
        SELECT period_id, source_order_id, CAST(target_seats AS BIGINT) AS target_seats,
               handling_ref
        FROM membership_team_seat_shrink_period
        WHERE shrink_id = $1
        ORDER BY period_id ASC
        "#,
    )
    .bind(shrink_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(|error| {
        CommerceServiceError::storage(format!(
            "failed to load team shrink future period handling: {error}"
        ))
    })?;
    let handling_ref = rows
        .first()
        .map(|row| text(row, "handling_ref"))
        .filter(|value| !value.trim().is_empty());
    let future_periods = rows
        .into_iter()
        .map(|row| TeamSubscriptionShrinkFuturePeriod {
            period_id: text(&row, "period_id"),
            source_order_id: text(&row, "source_order_id"),
            target_seats: integer(&row, "target_seats"),
        })
        .collect();
    Ok((handling_ref, future_periods))
}

pub(crate) async fn shrink_team_subscription(
    pool: &PgPool,
    organization_directory: &dyn IamOrganizationDirectory,
    command: TeamSubscriptionShrinkCommand,
) -> AppMembershipResult<TeamSubscriptionShrinkOutcome> {
    validate_shrink_command(&command)?;
    require_full_organization_team_seat_scope(
        organization_directory,
        &command.scope,
        organization_capability::TEAM_SEAT_MANAGE,
    )
    .await?;

    let tenant_id = command.scope.tenant_id.trim().to_owned();
    let organization_id = command.scope.organization_id.trim().to_owned();
    let subscription_id = command.subscription_id.trim().to_owned();
    let fingerprint = shrink_fingerprint(&command);
    let mut tx = pool.begin().await.map_err(|error| {
        CommerceServiceError::storage(format!("failed to begin team shrink: {error}"))
    })?;
    let lock_key =
        crate::shared::stable_membership_i64_id(&format!("{SHRINK_LOCK_PREFIX}{subscription_id}"));
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(lock_key)
        .execute(&mut *tx)
        .await
        .map_err(|error| {
            CommerceServiceError::storage(format!("failed to lock team shrink: {error}"))
        })?;

    if let Some(replay) = load_shrink_receipt(&mut tx, &command, &fingerprint).await? {
        tx.commit().await.map_err(|error| {
            CommerceServiceError::storage(format!("failed to commit team shrink replay: {error}"))
        })?;
        return Ok(replay);
    }

    let row = sqlx::query(
        r#"
        SELECT
            ms.id, ms.version AS subscription_version,
            CAST(ms.seats_purchased AS BIGINT) AS seats_purchased,
            ms.current_period_id, ms.status AS subscription_status,
            mp.id AS period_id,
            ms.organization_id AS subscription_organization_id,
            TO_CHAR(ms.expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"')
                AS subscription_expires_at,
            mp.status AS period_status,
            TO_CHAR(mp.starts_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"')
                AS period_starts_at,
            TO_CHAR(mp.ends_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"')
                AS period_ends_at,
            mt.id AS term_id,
            CAST(mt.seat_floor AS BIGINT) AS seat_floor,
            CAST(mt.seat_ceiling AS BIGINT) AS seat_ceiling,
            mt.seat_credit_monthly_amount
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
          AND (
                ms.subject_id = CAST($3 AS TEXT)
                OR ms.organization_id = CAST($3 AS TEXT)
              )
        FOR UPDATE OF ms
        "#,
    )
    .bind(&tenant_id)
    .bind(&subscription_id)
    .bind(&organization_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|error| {
        CommerceServiceError::storage(format!("failed to load team shrink subscription: {error}"))
    })?;
    let Some(row) = row else {
        return Err(CommerceServiceError::conflict(
            "team_subscription_inactive: the organization's bound team subscription was not found",
        ));
    };
    let accepted_at = parse_team_term_timestamp(&command.accepted_at).ok_or_else(|| {
        CommerceServiceError::validation("team seat shrink accepted_at is invalid")
    })?;
    let period_start = parse_team_term_timestamp(&text(&row, "period_starts_at"))
        .ok_or_else(|| CommerceServiceError::storage("team shrink period start is invalid"))?;
    let period_end = parse_team_term_timestamp(&text(&row, "period_ends_at"))
        .ok_or_else(|| CommerceServiceError::storage("team shrink period end is invalid"))?;
    let subscription_end = parse_team_term_timestamp(&text(&row, "subscription_expires_at"))
        .ok_or_else(|| {
            CommerceServiceError::storage("team shrink subscription expiry is invalid")
        })?;
    if text(&row, "subscription_status") != "active"
        || text(&row, "period_status") != "active"
        || accepted_at < period_start
        || accepted_at >= period_end
        || accepted_at >= subscription_end
        || text(&row, "current_period_id") != text(&row, "period_id")
    {
        return Err(CommerceServiceError::conflict(
            "team_subscription_inactive: team shrink requires an active current paid term",
        ));
    }
    if row
        .try_get::<Option<String>, _>("term_id")
        .ok()
        .flatten()
        .is_none()
    {
        return Err(CommerceServiceError::conflict(
            "team_term_price_unavailable: the current team term has no immutable commercial snapshot",
        ));
    }
    let future_period_rows = sqlx::query(
        r#"
        SELECT p.id, p.status,
               TO_CHAR(p.starts_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"')
                   AS starts_at,
               TO_CHAR(p.ends_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"')
                   AS ends_at,
               COALESCE(t.source_order_id, '') AS source_order_id
        FROM membership_period p
        LEFT JOIN membership_team_term t
          ON t.tenant_id = p.tenant_id
         AND t.subscription_id = p.subscription_id
         AND t.period_id = p.id
        WHERE p.tenant_id = CAST($1 AS TEXT)
          AND p.subscription_id = $2
          AND p.id <> $3
          AND p.status IN ('pending_activation', 'active')
          AND p.ends_at > CAST($4 AS TIMESTAMPTZ)
        ORDER BY p.starts_at ASC, p.id ASC
        "#,
    )
    .bind(&tenant_id)
    .bind(&subscription_id)
    .bind(&text(&row, "current_period_id"))
    .bind(&command.accepted_at)
    .fetch_all(&mut *tx)
    .await
    .map_err(|error| {
        CommerceServiceError::storage(format!("failed to inspect future team periods: {error}"))
    })?;
    let previous_seats = integer(&row, "seats_purchased");
    if integer(&row, "subscription_version") != command.expected_version {
        return Err(CommerceServiceError::conflict(
            "team_seat_shrink_version_conflict: subscriptionVersion does not match the current subscription",
        ));
    }
    let occupied_seats: i64 = sqlx::query_scalar(
        r#"
        SELECT COUNT(*)
        FROM membership_seat_assignment
        WHERE tenant_id = CAST($1 AS TEXT)
          AND subscription_id = $2
          AND state IN ('active', 'suspended')
        "#,
    )
    .bind(&tenant_id)
    .bind(&subscription_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|error| {
        CommerceServiceError::storage(format!("failed to count occupied team seats: {error}"))
    })?;
    let term_floor = integer(&row, "seat_floor").max(1);
    let floor_seats = term_floor.max(occupied_seats);
    if command.target_seats > previous_seats {
        return Err(CommerceServiceError::validation(
            "team_seat_shrink_target_invalid: targetSeats cannot exceed the current licensed seats; use add_seats to expand",
        ));
    }
    if command.target_seats < floor_seats {
        return Err(CommerceServiceError::conflict(format!(
            "team_seat_shrink_below_floor: targetSeats must be at least {floor_seats} (term minimum or occupied seats)"
        )));
    }
    if command.target_seats == previous_seats {
        tx.commit().await.map_err(|error| {
            CommerceServiceError::storage(format!("failed to commit team shrink no-op: {error}"))
        })?;
        return Ok(TeamSubscriptionShrinkOutcome {
            shrink_id: None,
            subscription_id,
            previous_seats,
            occupied_seats,
            floor_seats,
            target_seats: command.target_seats,
            version: command.expected_version,
            accepted_at: command.accepted_at,
            replayed: false,
            no_op: true,
            credit_cap_posting_id: None,
            handling_ref: None,
            future_periods: Vec::new(),
        });
    }

    // Future paid periods are a first-class part of the irreversible commit:
    // the caller must have frozen refund evidence for exactly this set with
    // the same target capacity. Membership does not reprice anything; it
    // confirms and records the authorized plan atomically with the shrink.
    let mut planned_future: Vec<TeamSubscriptionShrinkFuturePeriod> = Vec::new();
    let mut previous_boundary = period_end;
    for future in &future_period_rows {
        let starts_at = parse_team_term_timestamp(&text(future, "starts_at")).ok_or_else(|| {
            CommerceServiceError::storage("team shrink future period start is invalid")
        })?;
        let ends_at = parse_team_term_timestamp(&text(future, "ends_at")).ok_or_else(|| {
            CommerceServiceError::storage("team shrink future period end is invalid")
        })?;
        let source_order_id = text(future, "source_order_id");
        if source_order_id.trim().is_empty() {
            return Err(CommerceServiceError::conflict(
                "team_term_price_unavailable: a future paid period has no immutable order snapshot",
            ));
        }
        if starts_at != previous_boundary || ends_at <= starts_at {
            return Err(CommerceServiceError::conflict(
                "team_seat_shrink_future_periods_ambiguous: future paid periods do not continue the current term contiguously",
            ));
        }
        previous_boundary = ends_at;
        planned_future.push(TeamSubscriptionShrinkFuturePeriod {
            period_id: text(future, "id"),
            source_order_id,
            target_seats: command.target_seats,
        });
    }
    if !planned_future.is_empty() && previous_boundary != subscription_end {
        return Err(CommerceServiceError::conflict(
            "team_seat_shrink_future_periods_ambiguous: future paid periods do not reach the subscription expiry",
        ));
    }
    let mut requested_future = std::collections::BTreeMap::new();
    for period in &command.future_periods {
        requested_future.insert(
            period.period_id.trim().to_owned(),
            (
                period.source_order_id.trim().to_owned(),
                period.target_seats,
            ),
        );
    }
    let actual_future = planned_future
        .iter()
        .map(|period| {
            (
                period.period_id.clone(),
                (period.source_order_id.clone(), period.target_seats),
            )
        })
        .collect::<std::collections::BTreeMap<_, _>>();
    if requested_future != actual_future {
        return Err(CommerceServiceError::conflict(
            "team_seat_shrink_future_periods_mismatch: futurePeriods must confirm every paid future period, its source order and the target seats",
        ));
    }

    let shrink_id = format!("team-seat-shrink:{}", sdkwork_utils_rust::uuid());
    let updated = sqlx::query(
        r#"
        UPDATE membership_subscription
        SET seats_purchased = $1,
            version = version + 1,
            updated_at = CAST($2 AS TIMESTAMPTZ)
        WHERE id = $3
          AND tenant_id = CAST($4 AS TEXT)
          AND version = $5
          AND current_period_id = $6
          AND status = 'active'
        "#,
    )
    .bind(command.target_seats)
    .bind(&command.accepted_at)
    .bind(&subscription_id)
    .bind(&tenant_id)
    .bind(command.expected_version)
    .bind(&text(&row, "current_period_id"))
    .execute(&mut *tx)
    .await
    .map_err(|error| {
        CommerceServiceError::storage(format!("failed to shrink team subscription seats: {error}"))
    })?;
    if updated.rows_affected() != 1 {
        return Err(CommerceServiceError::conflict(
            "team_seat_shrink_version_conflict: the subscription changed while shrink was committing",
        ));
    }
    let credit_cap_posting_id = crate::team_credit::enqueue_team_credit_cap_in_tx(
        &mut tx,
        tenant_id.parse::<i64>().map_err(|_| {
            CommerceServiceError::conflict(
                "team_seat_shrink_organization_scope_required: tenant id is not numeric",
            )
        })?,
        &subscription_id,
        command.target_seats,
        &command.accepted_at,
        &shrink_id,
    )
    .await?;
    sqlx::query(
        r#"
        INSERT INTO membership_team_seat_shrink
            (id, uuid, tenant_id, organization_id, subscription_id, period_id,
             previous_seats, occupied_seats, floor_seats, target_seats,
             expected_version, idempotency_key, request_fingerprint,
             accepted_at, status, credit_cap_required, created_at)
        VALUES
            ($1, $2, CAST($3 AS TEXT), CAST($4 AS TEXT), $5, $6,
             $7, $8, $9, $10,
             $11, $12, $13, CAST($14 AS TIMESTAMPTZ), 'committed', $15,
             CAST($14 AS TIMESTAMPTZ))
        "#,
    )
    .bind(&shrink_id)
    .bind(sdkwork_utils_rust::uuid())
    .bind(&tenant_id)
    .bind(&organization_id)
    .bind(&subscription_id)
    .bind(&text(&row, "current_period_id"))
    .bind(previous_seats)
    .bind(occupied_seats)
    .bind(floor_seats)
    .bind(command.target_seats)
    .bind(command.expected_version)
    .bind(command.idempotency_key.trim())
    .bind(&fingerprint)
    .bind(&command.accepted_at)
    .bind(credit_cap_posting_id.is_some())
    .execute(&mut *tx)
    .await
    .map_err(|error| {
        CommerceServiceError::storage(format!("failed to persist team shrink receipt: {error}"))
    })?;
    let handling_ref = command
        .handling_ref
        .as_deref()
        .map(str::trim)
        .unwrap_or_default()
        .to_owned();
    for period in &planned_future {
        sqlx::query(
            r#"
            INSERT INTO membership_team_seat_shrink_period
                (id, uuid, tenant_id, organization_id, subscription_id, shrink_id,
                 period_id, source_order_id, previous_seats, target_seats,
                 handling_ref, accepted_at, created_at)
            VALUES
                ($1, $2, CAST($3 AS TEXT), CAST($4 AS TEXT), $5, $6,
                 $7, $8, $9, $10, $11, CAST($12 AS TIMESTAMPTZ), CAST($12 AS TIMESTAMPTZ))
            "#,
        )
        .bind(format!(
            "team-seat-shrink-period:{}",
            sdkwork_utils_rust::uuid()
        ))
        .bind(sdkwork_utils_rust::uuid())
        .bind(&tenant_id)
        .bind(&organization_id)
        .bind(&subscription_id)
        .bind(&shrink_id)
        .bind(&period.period_id)
        .bind(&period.source_order_id)
        .bind(previous_seats)
        .bind(period.target_seats)
        .bind(&handling_ref)
        .bind(&command.accepted_at)
        .execute(&mut *tx)
        .await
        .map_err(|error| {
            CommerceServiceError::storage(format!(
                "failed to persist team shrink future period handling: {error}"
            ))
        })?;
    }
    insert_seat_change_log(
        &mut tx,
        &tenant_id,
        &organization_id,
        &subscription_id,
        &command.scope.user_id,
        &command.scope.user_id,
        "seat_shrink",
        "team_seat_shrink",
        serde_json::json!({
            "previousSeats": previous_seats,
            "targetSeats": command.target_seats,
            "occupiedSeats": occupied_seats,
            "floorSeats": floor_seats,
            "creditCapPostingId": credit_cap_posting_id,
        }),
        &command.accepted_at,
    )
    .await?;
    tx.commit().await.map_err(|error| {
        CommerceServiceError::storage(format!("failed to commit team seat shrink: {error}"))
    })?;
    Ok(TeamSubscriptionShrinkOutcome {
        shrink_id: Some(shrink_id),
        subscription_id,
        previous_seats,
        occupied_seats,
        floor_seats,
        target_seats: command.target_seats,
        version: command.expected_version + 1,
        accepted_at: command.accepted_at,
        replayed: false,
        no_op: false,
        credit_cap_posting_id,
        handling_ref: if planned_future.is_empty() {
            None
        } else {
            Some(handling_ref)
        },
        future_periods: planned_future,
    })
}
