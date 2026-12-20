use sqlx::{PgPool, Postgres, Row, Transaction};

use crate::purchase_refund_types::MembershipPurchaseFulfillmentSnapshot;
use crate::{
    shared::{current_timestamp_string, stable_membership_i64_id},
    AppMembershipResult, AppMembershipSubject, CompensateMembershipPurchaseCommand,
    CompensateMembershipPurchaseOutcome, FulfillPaidMembershipPurchaseCommand,
    MembershipPurchaseRefundPort, PostgresCommerceMembershipStore,
};
use sdkwork_contract_service::CommerceServiceError;

pub(crate) async fn record_fulfillment_snapshot(
    tx: &mut Transaction<'_, Postgres>,
    command: &FulfillPaidMembershipPurchaseCommand,
    subscription_id: Option<&str>,
    period_id: Option<&str>,
    grant_ids: Vec<String>,
    previous_subscription_json: Option<String>,
) -> AppMembershipResult<MembershipPurchaseFulfillmentSnapshot> {
    validate_paid_amount(command.paid_amount, &command.currency_code)?;
    let snapshot = MembershipPurchaseFulfillmentSnapshot {
        tenant_id: command.subject.tenant_id,
        organization_id: command.subject.organization_id,
        owner_user_id: command.subject.user_id,
        order_id: command.order_id.trim().to_owned(),
        order_no: command.order_no.trim().to_owned(),
        action: command.action.trim().to_ascii_lowercase(),
        package_id: command.package_id,
        seats: command.seats,
        paid_amount: command.paid_amount,
        currency_code: normalized_currency(&command.currency_code),
        subscription_id: subscription_id.map(str::to_owned),
        period_id: period_id.map(str::to_owned),
        grant_ids,
        previous_subscription_json,
        request_no: command.request_no.trim().to_owned(),
        idempotency_key: command.idempotency_key.trim().to_owned(),
        paid_at: command.paid_at.clone(),
    };
    let row = sqlx::query(
        r#"
        INSERT INTO membership_purchase_fulfillment
            (id, tenant_id, organization_id, owner_user_id, order_id, order_no,
             action, package_id, seats, paid_amount, currency_code, subscription_id,
             period_id, grant_ids, previous_subscription_json, request_no,
             idempotency_key, paid_at, created_at, updated_at)
        VALUES
            ($1, CAST($2 AS TEXT), CAST($3 AS TEXT), CAST($4 AS TEXT), $5, $6,
             $7, $8, $9, $10, $11, $12, $13, $14::JSONB, $15::JSONB, $16,
             $17, CAST($18 AS TIMESTAMPTZ), CAST($18 AS TIMESTAMPTZ), CAST($18 AS TIMESTAMPTZ))
        ON CONFLICT (tenant_id, order_id) DO UPDATE SET updated_at = excluded.updated_at
        WHERE (membership_purchase_fulfillment.organization_id,
               membership_purchase_fulfillment.owner_user_id,
               membership_purchase_fulfillment.order_no,
               membership_purchase_fulfillment.action,
               membership_purchase_fulfillment.package_id,
               membership_purchase_fulfillment.seats,
               membership_purchase_fulfillment.paid_amount,
               membership_purchase_fulfillment.currency_code,
               membership_purchase_fulfillment.subscription_id,
               membership_purchase_fulfillment.period_id,
               membership_purchase_fulfillment.grant_ids,
               membership_purchase_fulfillment.previous_subscription_json,
               membership_purchase_fulfillment.request_no,
               membership_purchase_fulfillment.idempotency_key,
               membership_purchase_fulfillment.paid_at)
              IS NOT DISTINCT FROM
              (excluded.organization_id, excluded.owner_user_id, excluded.order_no,
               excluded.action, excluded.package_id, excluded.seats,
               excluded.paid_amount, excluded.currency_code, excluded.subscription_id,
               excluded.period_id, excluded.grant_ids, excluded.previous_subscription_json,
               excluded.request_no, excluded.idempotency_key, excluded.paid_at)
        RETURNING id, tenant_id, organization_id, owner_user_id, order_id, order_no,
                  action, package_id, seats, paid_amount, currency_code, subscription_id,
                  period_id, grant_ids, previous_subscription_json, request_no,
                  idempotency_key, paid_at::TEXT AS paid_at
        "#,
    )
    .bind(crate::entity_id::next_snowflake_id())
    .bind(command.subject.tenant_id)
    .bind(command.subject.organization_id)
    .bind(command.subject.user_id)
    .bind(&snapshot.order_id)
    .bind(&snapshot.order_no)
    .bind(&snapshot.action)
    .bind(snapshot.package_id)
    .bind(snapshot.seats)
    .bind(snapshot.paid_amount)
    .bind(&snapshot.currency_code)
    .bind(&snapshot.subscription_id)
    .bind(&snapshot.period_id)
    .bind(serde_json::to_string(&snapshot.grant_ids).map_err(|_| {
        CommerceServiceError::invalid_state("failed to serialize membership fulfillment grants")
    })?)
    .bind(
        snapshot
            .previous_subscription_json
            .as_deref()
            .unwrap_or("null"),
    )
    .bind(&snapshot.request_no)
    .bind(&snapshot.idempotency_key)
    .bind(&snapshot.paid_at)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|error| {
        crate::postgres::store_error("failed to persist membership fulfillment snapshot", error)
    })?
    .ok_or_else(|| {
        CommerceServiceError::conflict(
            "membership fulfillment order was replayed with different facts",
        )
    })?;
    map_snapshot(&row)
}

pub(crate) async fn load_previous_subscription(
    tx: &mut Transaction<'_, Postgres>,
    tenant_id: i64,
    organization_subject_id: &str,
    organization_scope: i64,
    membership_id: &str,
) -> AppMembershipResult<Option<String>> {
    let row = sqlx::query(
        r#"
        SELECT to_jsonb(ms) AS subscription_json
        FROM membership_subscription ms
        WHERE ms.tenant_id = CAST($1 AS TEXT)
          AND ms.id = CAST($2 AS TEXT)
          AND ms.organization_id IN (CAST($3 AS TEXT), CAST($4 AS TEXT))
        LIMIT 1
        "#,
    )
    .bind(tenant_id)
    .bind(membership_id)
    .bind(organization_subject_id)
    .bind(organization_scope)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|error| {
        crate::postgres::store_error("failed to snapshot membership subscription", error)
    })?;
    row.map(|row| {
        let value: serde_json::Value = row.try_get("subscription_json").map_err(|_| {
            CommerceServiceError::invalid_state("membership subscription snapshot is invalid")
        })?;
        serde_json::to_string(&value).map_err(|_| {
            CommerceServiceError::invalid_state("membership subscription snapshot is invalid")
        })
    })
    .transpose()
}

pub(crate) async fn load_fulfillment_grant_ids(
    tx: &mut Transaction<'_, Postgres>,
    tenant_id: i64,
    period_id: &str,
) -> AppMembershipResult<Vec<String>> {
    let rows = sqlx::query(
        r#"
        SELECT id FROM membership_entitlement_grant
        WHERE tenant_id = CAST($1 AS TEXT) AND period_id = CAST($2 AS TEXT)
        ORDER BY id
        "#,
    )
    .bind(tenant_id)
    .bind(period_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(|error| {
        crate::postgres::store_error("failed to load membership fulfillment grants", error)
    })?;
    Ok(rows.iter().map(|row| string_cell(row, "id")).collect())
}

pub(crate) async fn load_seat_expansion_subscription_id(
    tx: &mut Transaction<'_, Postgres>,
    tenant_id: i64,
    organization_subject_id: &str,
    plan_id: &str,
    package_id: &str,
) -> AppMembershipResult<String> {
    let row = sqlx::query(
        r#"
        SELECT id FROM membership_subscription
        WHERE tenant_id = CAST($1 AS TEXT) AND subject_type = 'organization'
          AND subject_id = CAST($2 AS TEXT) AND status IN ('active', 'grace_period')
          AND (plan_id = CAST($3 AS TEXT) OR package_id = CAST($4 AS TEXT))
        ORDER BY expires_at DESC, created_at DESC, id DESC LIMIT 1
        "#,
    )
    .bind(tenant_id)
    .bind(organization_subject_id)
    .bind(plan_id)
    .bind(package_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(|error| {
        crate::postgres::store_error("failed to load seat expansion subscription", error)
    })?;
    Ok(string_cell(&row, "id"))
}

pub(crate) async fn compensate_paid_purchase(
    pool: &PgPool,
    command: CompensateMembershipPurchaseCommand,
) -> AppMembershipResult<CompensateMembershipPurchaseOutcome> {
    validate_compensation(&command)?;
    let fingerprint = command.fingerprint()?;
    let mut tx = pool.begin().await.map_err(|error| {
        crate::postgres::store_error("failed to begin membership refund compensation", error)
    })?;
    lock_subject(&mut tx, command.subject).await?;
    // One full refund per order. The refund_id is only the caller's transport
    // identity: a retry under a new refund_id must not subtract the order's
    // effects a second time. The subject lock serializes this lookup/insert.
    if let Some((existing_id, existing_refund_id, existing_amount, existing_currency, status)) =
        load_refund_receipt_by_order(
            &mut tx,
            command.subject.tenant_id,
            command.subject.organization_id,
            command.subject.user_id,
            command.order_id.trim(),
        )
        .await?
    {
        if existing_refund_id != command.refund_id.trim() {
            if status == "compensated"
                && existing_amount == command.amount
                && existing_currency == normalized_currency(&command.currency_code)
            {
                tx.commit().await.map_err(|error| {
                    crate::postgres::store_error(
                        "failed to commit membership order refund replay",
                        error,
                    )
                })?;
                return Ok(CompensateMembershipPurchaseOutcome {
                    accepted: true,
                    replayed: true,
                    fulfillment_status: "compensated".to_owned(),
                    compensation_id: existing_id,
                });
            }
            return Err(CommerceServiceError::conflict(
                "membership refund for this order was already claimed with different facts",
            ));
        }
    }
    let receipt_id = claim_refund_receipt(&mut tx, &command, &fingerprint).await?;
    let replay = load_refund_receipt(&mut tx, &receipt_id).await?;
    if replay {
        tx.commit().await.map_err(|error| {
            crate::postgres::store_error("failed to commit membership refund replay", error)
        })?;
        return Ok(CompensateMembershipPurchaseOutcome {
            accepted: true,
            replayed: true,
            fulfillment_status: "compensated".to_owned(),
            compensation_id: receipt_id,
        });
    }
    let snapshot = load_fulfillment_snapshot_for_update(&mut tx, &command).await?;
    if snapshot.paid_amount != command.amount
        || snapshot.currency_code != normalized_currency(&command.currency_code)
    {
        return Err(CommerceServiceError::conflict(
            "membership refund amount or currency does not match the paid order",
        ));
    }
    if snapshot.subscription_id.is_none() {
        return Err(CommerceServiceError::invalid_state(
            "membership fulfillment snapshot has no subscription",
        ));
    }
    if let Some(subscription_id) = snapshot.subscription_id.as_deref() {
        let row = sqlx::query(
            r#"
            SELECT id, source_order_id, current_period_id
            FROM membership_subscription
            WHERE tenant_id = CAST($1 AS TEXT) AND id = CAST($2 AS TEXT)
              AND owner_user_id = CAST($3 AS TEXT)
            FOR UPDATE
            "#,
        )
        .bind(command.subject.tenant_id)
        .bind(subscription_id)
        .bind(command.subject.user_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|error| {
            crate::postgres::store_error("failed to lock membership refund subscription", error)
        })?
        .ok_or_else(|| {
            CommerceServiceError::not_found("membership refund subscription was not found")
        })?;
        if matches!(snapshot.action.as_str(), "purchase" | "renew" | "upgrade")
            && string_cell(&row, "source_order_id") != snapshot.order_id
        {
            return Err(CommerceServiceError::conflict(
                "a later membership purchase superseded the refunded order",
            ));
        }
    }
    let grants =
        load_snapshot_grants_for_update(&mut tx, command.subject, &snapshot.grant_ids).await?;
    compensate_grants(&mut tx, &command, &grants).await?;
    match snapshot.action.as_str() {
        "purchase" => cancel_purchased_subscription(&mut tx, command.subject, &snapshot).await?,
        "renew" | "upgrade" => {
            restore_previous_subscription(&mut tx, command.subject, &snapshot).await?
        }
        "add_seats" => remove_purchased_seats(&mut tx, command.subject, &snapshot).await?,
        "recharge" => {}
        action => {
            return Err(CommerceServiceError::conflict(format!(
                "membership refund action {action} is not compensable"
            )))
        }
    }
    if let Some(subscription_id) = snapshot.subscription_id.as_deref() {
        crate::team_credit::apply_team_credit_refund_in_tx(
            &mut tx,
            command.subject.tenant_id,
            subscription_id,
            &snapshot.action,
            &snapshot.order_id,
            snapshot.period_id.as_deref(),
            &receipt_id,
            &current_timestamp_string(),
        )
        .await?;
    }
    sqlx::query(
        r#"
        UPDATE membership_purchase_refund_receipt
        SET status = 'compensated', compensated_at = CAST($2 AS TIMESTAMPTZ), updated_at = CAST($2 AS TIMESTAMPTZ)
        WHERE id = $1 AND tenant_id = CAST($3 AS TEXT) AND status = 'compensating'
        "#,
    )
    .bind(&receipt_id)
    .bind(current_timestamp_string())
    .bind(command.subject.tenant_id)
    .execute(&mut *tx)
    .await
    .map_err(|error| crate::postgres::store_error("failed to complete membership refund receipt", error))?;
    sqlx::query(
        r#"
        INSERT INTO membership_change_log
            (id, uuid, tenant_id, organization_id, subscription_id, user_id, action,
             from_status, to_status, from_plan_id, operator_id, operator_type, reason,
             metadata, created_at)
        VALUES
            ($1, $2, $3, $4, $5, $6,
             'refund_compensation', NULL, NULL, NULL, $6, 'user', $7,
             $8::JSONB, CAST($9 AS TIMESTAMPTZ))
        "#,
    )
    .bind(stable_membership_i64_id(&format!(
        "membership-refund-audit:{}",
        receipt_id
    )))
    .bind(sdkwork_utils_rust::uuid())
    .bind(command.subject.tenant_id)
    .bind(command.subject.organization_id)
    .bind(
        snapshot
            .subscription_id
            .as_deref()
            .map(stable_membership_i64_id),
    )
    .bind(command.subject.user_id)
    .bind(command.refund_no.trim())
    .bind(
        serde_json::json!({
            "refundId": command.refund_id.trim(),
            "refundNo": command.refund_no.trim(),
            "orderId": command.order_id.trim(),
            "orderNo": snapshot.order_no,
            "subscriptionId": snapshot.subscription_id,
            "periodId": snapshot.period_id,
            "action": snapshot.action,
            "amount": command.amount,
            "currencyCode": normalized_currency(&command.currency_code),
            "compensationId": receipt_id,
        })
        .to_string(),
    )
    .bind(current_timestamp_string())
    .execute(&mut *tx)
    .await
    .map_err(|error| {
        crate::postgres::store_error("failed to audit membership refund compensation", error)
    })?;
    tx.commit().await.map_err(|error| {
        crate::postgres::store_error("failed to commit membership refund compensation", error)
    })?;
    Ok(CompensateMembershipPurchaseOutcome {
        accepted: true,
        replayed: false,
        fulfillment_status: "compensated".to_owned(),
        compensation_id: receipt_id,
    })
}

fn validate_compensation(command: &CompensateMembershipPurchaseCommand) -> AppMembershipResult<()> {
    if command.subject.tenant_id <= 0
        || command.subject.user_id <= 0
        || command.subject.organization_id < 0
    {
        return Err(CommerceServiceError::validation(
            "membership refund subject is invalid",
        ));
    }
    if command.refund_id.trim().is_empty()
        || command.refund_no.trim().is_empty()
        || command.order_id.trim().is_empty()
        || command.request_no.trim().is_empty()
        || command.idempotency_key.trim().is_empty()
    {
        return Err(CommerceServiceError::validation(
            "membership refund identity is required",
        ));
    }
    validate_paid_amount(command.amount, &command.currency_code)
}

fn validate_paid_amount(amount: i64, currency: &str) -> AppMembershipResult<()> {
    if amount <= 0 {
        return Err(CommerceServiceError::validation(
            "membership paid amount must be greater than zero",
        ));
    }
    let currency = normalized_currency(currency);
    if currency.len() != 3 || !currency.bytes().all(|value| value.is_ascii_alphabetic()) {
        return Err(CommerceServiceError::validation(
            "membership paid currency must be an ISO 4217 code",
        ));
    }
    Ok(())
}

fn normalized_currency(value: &str) -> String {
    value.trim().to_ascii_uppercase()
}

async fn lock_subject(
    tx: &mut Transaction<'_, Postgres>,
    subject: AppMembershipSubject,
) -> AppMembershipResult<()> {
    let key = crate::shared::stable_membership_i64_id(&format!(
        "membership-paid-fulfillment:{}:{}:{}",
        subject.tenant_id, subject.organization_id, subject.user_id
    ));
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(key)
        .execute(&mut **tx)
        .await
        .map_err(|error| {
            crate::postgres::store_error("failed to lock membership refund subject", error)
        })?;
    Ok(())
}

async fn claim_refund_receipt(
    tx: &mut Transaction<'_, Postgres>,
    command: &CompensateMembershipPurchaseCommand,
    fingerprint: &str,
) -> AppMembershipResult<String> {
    let row = sqlx::query(
        r#"
        INSERT INTO membership_purchase_refund_receipt
            (id, tenant_id, organization_id, refund_id, refund_no, order_id,
             amount, currency_code, request_fingerprint, request_no,
             idempotency_key, status, created_at, updated_at)
        VALUES
            ($1, CAST($2 AS TEXT), CAST($3 AS TEXT), $4, $5, $6, $7, $8, $9, $10,
             $11, 'compensating', CAST($12 AS TIMESTAMPTZ), CAST($12 AS TIMESTAMPTZ))
        ON CONFLICT (tenant_id, refund_id) DO NOTHING
        RETURNING id
        "#,
    )
    .bind(crate::entity_id::next_snowflake_id())
    .bind(command.subject.tenant_id)
    .bind(command.subject.organization_id)
    .bind(command.refund_id.trim())
    .bind(command.refund_no.trim())
    .bind(command.order_id.trim())
    .bind(command.amount)
    .bind(normalized_currency(&command.currency_code))
    .bind(fingerprint)
    .bind(command.request_no.trim())
    .bind(command.idempotency_key.trim())
    .bind(current_timestamp_string())
    .fetch_optional(&mut **tx)
    .await
    .map_err(|error| {
        crate::postgres::store_error("failed to claim membership refund receipt", error)
    })?;
    if let Some(row) = row {
        return Ok(string_cell(&row, "id"));
    }
    let row = sqlx::query(
        r#"
        SELECT id, refund_no, order_id, amount, currency_code, request_fingerprint, status
        FROM membership_purchase_refund_receipt
        WHERE tenant_id = CAST($1 AS TEXT) AND refund_id = CAST($2 AS TEXT)
        FOR UPDATE
        "#,
    )
    .bind(command.subject.tenant_id)
    .bind(command.refund_id.trim())
    .fetch_one(&mut **tx)
    .await
    .map_err(|error| {
        crate::postgres::store_error("failed to load membership refund receipt", error)
    })?;
    if string_cell(&row, "refund_no") != command.refund_no.trim()
        || string_cell(&row, "order_id") != command.order_id.trim()
        || integer_cell(&row, "amount") != command.amount
        || string_cell(&row, "currency_code") != normalized_currency(&command.currency_code)
        || string_cell(&row, "request_fingerprint") != fingerprint
    {
        return Err(CommerceServiceError::conflict(
            "membership refund id was reused with different facts",
        ));
    }
    Ok(string_cell(&row, "id"))
}

async fn load_refund_receipt(
    tx: &mut Transaction<'_, Postgres>,
    receipt_id: &str,
) -> AppMembershipResult<bool> {
    sqlx::query_scalar(
        "SELECT status = 'compensated' FROM membership_purchase_refund_receipt WHERE id = $1",
    )
    .bind(receipt_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(|error| {
        crate::postgres::store_error("failed to inspect membership refund receipt", error)
    })
}

/// Loads the durable refund receipt already owned by an order, if any. A full
/// refund cannot be applied twice just because the caller chose a new
/// `refundId`; the order is the business identity.
async fn load_refund_receipt_by_order(
    tx: &mut Transaction<'_, Postgres>,
    tenant_id: i64,
    organization_id: i64,
    owner_user_id: i64,
    order_id: &str,
) -> AppMembershipResult<Option<(String, String, i64, String, String)>> {
    let tenant_text = tenant_id.to_string();
    let organization_text = organization_id.to_string();
    let owner_user_text = owner_user_id.to_string();
    sqlx::query_as::<_, (String, String, i64, String, String)>(
        r#"
        SELECT receipt.id, receipt.refund_id, CAST(receipt.amount AS BIGINT),
               receipt.currency_code, receipt.status
        FROM membership_purchase_refund_receipt receipt
        JOIN membership_purchase_fulfillment fulfillment
          ON fulfillment.tenant_id = receipt.tenant_id
         AND fulfillment.order_id = receipt.order_id
        WHERE receipt.tenant_id = CAST($1 AS TEXT)
          AND receipt.order_id = CAST($2 AS TEXT)
          AND receipt.organization_id = CAST($3 AS TEXT)
          AND fulfillment.owner_user_id = CAST($4 AS TEXT)
        ORDER BY receipt.created_at ASC, receipt.id ASC
        LIMIT 1
        "#,
    )
    .bind(&tenant_text)
    .bind(order_id)
    .bind(&organization_text)
    .bind(&owner_user_text)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|error| {
        crate::postgres::store_error("failed to inspect membership refund receipt by order", error)
    })
}

async fn load_fulfillment_snapshot_for_update(
    tx: &mut Transaction<'_, Postgres>,
    command: &CompensateMembershipPurchaseCommand,
) -> AppMembershipResult<MembershipPurchaseFulfillmentSnapshot> {
    let row = sqlx::query(
        r#"
        SELECT id, tenant_id, organization_id, owner_user_id, order_id, order_no,
               action, package_id, seats, paid_amount, currency_code, subscription_id,
               period_id, grant_ids, previous_subscription_json, request_no,
               idempotency_key, paid_at::TEXT AS paid_at
        FROM membership_purchase_fulfillment
        WHERE tenant_id = CAST($1 AS TEXT) AND order_id = CAST($2 AS TEXT)
        FOR UPDATE
        "#,
    )
    .bind(command.subject.tenant_id)
    .bind(command.order_id.trim())
    .fetch_optional(&mut **tx)
    .await
    .map_err(|error| {
        crate::postgres::store_error("failed to load membership fulfillment for refund", error)
    })?
    .ok_or_else(|| {
        CommerceServiceError::invalid_state("paid membership fulfillment snapshot is unavailable")
    })?;
    let snapshot = map_snapshot(&row)?;
    if snapshot.organization_id != command.subject.organization_id
        || snapshot.owner_user_id != command.subject.user_id
    {
        return Err(CommerceServiceError::not_found(
            "paid membership fulfillment was not found",
        ));
    }
    Ok(snapshot)
}

#[derive(Debug, Clone)]
pub(crate) struct RefundGrant {
    id: String,
    account_id: String,
    benefit_id: String,
    subject_id: String,
    quantity: i64,
}

async fn load_snapshot_grants_for_update(
    tx: &mut Transaction<'_, Postgres>,
    subject: AppMembershipSubject,
    grant_ids: &[String],
) -> AppMembershipResult<Vec<RefundGrant>> {
    let mut grants = Vec::with_capacity(grant_ids.len());
    for grant_id in grant_ids {
        let row = sqlx::query(
            r#"
            SELECT g.id, CAST(g.granted_quantity AS BIGINT) AS granted_quantity,
                   g.status, a.id AS account_id, g.benefit_id, g.subject_id
            FROM membership_entitlement_grant g
            JOIN membership_entitlement_account a
              ON a.tenant_id = g.tenant_id AND a.subject_type = g.subject_type
             AND a.subject_id = g.subject_id AND a.benefit_id = g.benefit_id
            WHERE g.tenant_id = CAST($1 AS TEXT) AND g.id = CAST($2 AS TEXT)
              AND g.organization_id = CAST($4 AS TEXT)
              AND g.subject_type = 'user' AND g.subject_id = CAST($3 AS TEXT)
            FOR UPDATE OF g, a
            "#,
        )
        .bind(subject.tenant_id)
        .bind(grant_id)
        .bind(subject.user_id)
        .bind(subject.organization_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(|error| {
            crate::postgres::store_error("failed to lock membership refund grant", error)
        })?
        .ok_or_else(|| {
            CommerceServiceError::invalid_state("membership fulfillment grant is unavailable")
        })?;
        if string_cell(&row, "status") == "cancelled" {
            return Err(CommerceServiceError::conflict(
                "membership fulfillment grant was already cancelled",
            ));
        }
        let quantity = integer_cell(&row, "granted_quantity");
        if quantity <= 0 {
            return Err(CommerceServiceError::invalid_state(
                "membership fulfillment grant quantity is invalid",
            ));
        }
        grants.push(RefundGrant {
            id: string_cell(&row, "id"),
            account_id: string_cell(&row, "account_id"),
            benefit_id: string_cell(&row, "benefit_id"),
            subject_id: string_cell(&row, "subject_id"),
            quantity,
        });
    }
    Ok(grants)
}

async fn compensate_grants(
    tx: &mut Transaction<'_, Postgres>,
    command: &CompensateMembershipPurchaseCommand,
    grants: &[RefundGrant],
) -> AppMembershipResult<()> {
    let now = current_timestamp_string();
    for grant in grants {
        let consumed = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM membership_entitlement_ledger_entry WHERE tenant_id = CAST($1 AS TEXT) AND grant_id = $2 AND direction = 'debit')"
        ).bind(command.subject.tenant_id).bind(&grant.id).fetch_one(&mut **tx).await
        .map_err(|error| crate::postgres::store_error("failed to inspect membership grant consumption", error))?;
        if consumed {
            return Err(CommerceServiceError::conflict(
                "membership entitlement was consumed and cannot be refunded automatically",
            ));
        }
        let credit = sqlx::query(
            "SELECT id, CAST(balance_after AS BIGINT) AS balance_after, CAST(amount AS BIGINT) AS amount FROM membership_entitlement_ledger_entry WHERE tenant_id = CAST($1 AS TEXT) AND grant_id = $2 AND direction = 'credit' ORDER BY created_at LIMIT 1"
        ).bind(command.subject.tenant_id).bind(&grant.id).fetch_one(&mut **tx).await
        .map_err(|error| crate::postgres::store_error("failed to load membership grant credit", error))?;
        if integer_cell(&credit, "amount") != grant.quantity {
            return Err(CommerceServiceError::invalid_state(
                "membership grant credit amount is inconsistent",
            ));
        }
        let account = sqlx::query(
            "SELECT CAST(total_granted AS BIGINT) AS total_granted, CAST(balance AS BIGINT) AS balance FROM membership_entitlement_account WHERE tenant_id = CAST($1 AS TEXT) AND id = $2 FOR UPDATE"
        ).bind(command.subject.tenant_id).bind(&grant.account_id).fetch_one(&mut **tx).await
        .map_err(|error| crate::postgres::store_error("failed to lock membership refund account", error))?;
        let total_granted = integer_cell(&account, "total_granted");
        let balance = integer_cell(&account, "balance");
        if total_granted < grant.quantity || balance < grant.quantity {
            return Err(CommerceServiceError::conflict(
                "membership entitlement account has insufficient unconsumed balance",
            ));
        }
        let compensation_id = format!(
            "membership-refund-{}-{}",
            command.refund_id.trim(),
            grant.id
        );
        sqlx::query(
            r#"
            UPDATE membership_entitlement_grant SET status = 'cancelled', updated_at = CAST($2 AS TIMESTAMPTZ)
            WHERE id = $1 AND tenant_id = CAST($3 AS TEXT) AND status <> 'cancelled'
            "#
        ).bind(&grant.id).bind(&now).bind(command.subject.tenant_id).execute(&mut **tx).await
        .map_err(|error| crate::postgres::store_error("failed to cancel membership refund grant", error))?;
        let new_balance = balance - grant.quantity;
        sqlx::query(
            r#"
            UPDATE membership_entitlement_account
            SET total_granted = CAST(CAST(total_granted AS BIGINT) - $1 AS TEXT),
                balance = CAST(CAST(balance AS BIGINT) - $1 AS TEXT),
                status = CASE WHEN CAST(total_granted AS BIGINT) - $1 = 0 THEN 'cancelled' ELSE status END,
                version = version + 1, updated_at = CAST($2 AS TIMESTAMPTZ)
            WHERE id = $3 AND tenant_id = CAST($4 AS TEXT)
            "#
        ).bind(grant.quantity).bind(&now).bind(&grant.account_id).bind(command.subject.tenant_id).execute(&mut **tx).await
        .map_err(|error| crate::postgres::store_error("failed to debit membership refund account", error))?;
        sqlx::query(
            r#"
            INSERT INTO membership_entitlement_ledger_entry
                (id, tenant_id, organization_id, ledger_no, account_id, grant_id, benefit_id,
                 subject_type, subject_id, direction, amount, balance_after, business_type,
                 source_type, source_id, request_no, idempotency_key, reversed_ledger_id,
                 occurred_at, created_at)
            VALUES
                ($1, CAST($2 AS TEXT), CAST($3 AS TEXT), $1, $4, $5, $6, 'user', CAST($7 AS TEXT),
                 'debit', CAST($8 AS TEXT), CAST($9 AS TEXT), 'membership_refund',
                 'membership_purchase_refund', $10, $11, $12, $13,
                 CAST($14 AS TIMESTAMPTZ), CAST($14 AS TIMESTAMPTZ))
            "#,
        )
        .bind(&compensation_id)
        .bind(command.subject.tenant_id)
        .bind(command.subject.organization_id)
        .bind(&grant.account_id)
        .bind(&grant.id)
        .bind(&grant.benefit_id)
        .bind(&grant.subject_id)
        .bind(grant.quantity)
        .bind(new_balance)
        .bind(command.refund_id.trim())
        .bind(command.request_no.trim())
        .bind(&compensation_id)
        .bind(string_cell(&credit, "id"))
        .bind(&now)
        .execute(&mut **tx)
        .await
        .map_err(|error| {
            crate::postgres::store_error("failed to append membership refund ledger", error)
        })?;
    }
    let mut account_ids = grants
        .iter()
        .map(|grant| grant.account_id.as_str())
        .collect::<Vec<_>>();
    account_ids.sort_unstable();
    account_ids.dedup();
    for account_id in account_ids {
        sqlx::query(
            r#"
            UPDATE membership_entitlement_account a
            SET expires_at = (SELECT MAX(g.expires_at) FROM membership_entitlement_grant g
                              WHERE g.tenant_id = a.tenant_id AND g.subject_type = a.subject_type
                                AND g.subject_id = a.subject_id AND g.benefit_id = a.benefit_id
                                AND g.status <> 'cancelled'),
                status = CASE
                    WHEN EXISTS (SELECT 1 FROM membership_entitlement_grant g
                        WHERE g.tenant_id = a.tenant_id AND g.subject_type = a.subject_type
                          AND g.subject_id = a.subject_id AND g.benefit_id = a.benefit_id
                          AND g.status <> 'cancelled')
                    THEN CASE WHEN a.expires_at IS NOT NULL AND a.expires_at <= CAST($2 AS TIMESTAMPTZ)
                              THEN 'expired' ELSE 'active' END
                    ELSE 'cancelled'
                END,
                version = a.version + 1, updated_at = CAST($2 AS TIMESTAMPTZ)
            WHERE a.tenant_id = CAST($1 AS TEXT) AND a.id = $3
            "#,
        )
        .bind(command.subject.tenant_id)
        .bind(&now)
        .bind(account_id)
        .execute(&mut **tx)
        .await
        .map_err(|error| {
            crate::postgres::store_error("failed to recompute refunded entitlement account", error)
        })?;
    }
    Ok(())
}

async fn cancel_purchased_subscription(
    tx: &mut Transaction<'_, Postgres>,
    subject: AppMembershipSubject,
    snapshot: &MembershipPurchaseFulfillmentSnapshot,
) -> AppMembershipResult<()> {
    let subscription_id = snapshot
        .subscription_id
        .as_deref()
        .ok_or_else(|| CommerceServiceError::invalid_state("membership subscription is missing"))?;
    let period_id = snapshot
        .period_id
        .as_deref()
        .ok_or_else(|| CommerceServiceError::invalid_state("membership period is missing"))?;
    let now = current_timestamp_string();
    let seats = sqlx::query(
        "SELECT id, user_id, seat_no FROM membership_seat_assignment WHERE tenant_id = CAST($1 AS TEXT) AND subscription_id = $2 AND state IN ('active', 'suspended') FOR UPDATE"
    ).bind(subject.tenant_id).bind(subscription_id).fetch_all(&mut **tx).await
    .map_err(|error| crate::postgres::store_error("failed to lock refunded membership seats", error))?;
    for seat in &seats {
        let seat_id = string_cell(seat, "id");
        sqlx::query(
            "UPDATE membership_seat_assignment SET state = 'revoked', revoked_at = CAST($2 AS TIMESTAMPTZ), revoked_reason = 'membership_purchase_refunded', revoke_actor_user_id = CAST($3 AS TEXT), version = version + 1, updated_at = CAST($2 AS TIMESTAMPTZ) WHERE id = $1"
        ).bind(&seat_id).bind(&now).bind(subject.user_id).execute(&mut **tx).await
        .map_err(|error| crate::postgres::store_error("failed to revoke refunded membership seat", error))?;
        // A closed grant must not keep an active source claim (INV-02).
        sqlx::query(
            "UPDATE membership_seat_source_claim SET state = 'revoked', closed_at = CAST($2 AS TIMESTAMPTZ), close_reason = 'membership_purchase_refunded', updated_at = CAST($2 AS TIMESTAMPTZ) WHERE tenant_id = CAST($1 AS TEXT) AND subscription_id = $3 AND assignment_id = CAST($4 AS TEXT) AND state = 'active'"
        ).bind(subject.tenant_id).bind(&now).bind(subscription_id).bind(&seat_id).execute(&mut **tx).await
        .map_err(|error| crate::postgres::store_error("failed to close refunded membership seat claims", error))?;
    }
    sqlx::query(
        "UPDATE membership_period SET status = 'cancelled', updated_at = CAST($2 AS TIMESTAMPTZ) WHERE tenant_id = CAST($1 AS TEXT) AND id = $3"
    ).bind(subject.tenant_id).bind(&now).bind(period_id).execute(&mut **tx).await
    .map_err(|error| crate::postgres::store_error("failed to cancel refunded membership period", error))?;
    sqlx::query(
        "UPDATE membership_subscription SET status = 'cancelled', seats_used = 0, version = version + 1, updated_at = CAST($2 AS TIMESTAMPTZ) WHERE tenant_id = CAST($1 AS TEXT) AND id = $3"
    ).bind(subject.tenant_id).bind(&now).bind(subscription_id).execute(&mut **tx).await
    .map_err(|error| crate::postgres::store_error("failed to cancel refunded membership subscription", error))?;
    Ok(())
}

async fn restore_previous_subscription(
    tx: &mut Transaction<'_, Postgres>,
    subject: AppMembershipSubject,
    snapshot: &MembershipPurchaseFulfillmentSnapshot,
) -> AppMembershipResult<()> {
    let previous = snapshot
        .previous_subscription_json
        .as_deref()
        .ok_or_else(|| {
            CommerceServiceError::invalid_state(
                "membership renewal refund requires the previous subscription snapshot",
            )
        })?;
    let subscription_id = snapshot
        .subscription_id
        .as_deref()
        .ok_or_else(|| CommerceServiceError::invalid_state("membership subscription is missing"))?;
    let period_id = snapshot
        .period_id
        .as_deref()
        .ok_or_else(|| CommerceServiceError::invalid_state("membership period is missing"))?;
    let now = current_timestamp_string();
    sqlx::query(
        "UPDATE membership_period SET status = 'cancelled', updated_at = CAST($2 AS TIMESTAMPTZ) WHERE tenant_id = CAST($1 AS TEXT) AND id = $3"
    ).bind(subject.tenant_id).bind(&now).bind(period_id).execute(&mut **tx).await
    .map_err(|error| crate::postgres::store_error("failed to cancel renewed membership period", error))?;
    sqlx::query(
        r#"
        UPDATE membership_subscription ms
        SET plan_id = p.plan_id, plan_version_id = p.plan_version_id, package_id = p.package_id,
            current_period_id = p.current_period_id, source_order_id = p.source_order_id,
            starts_at = p.starts_at, expires_at = p.expires_at, category = p.category,
            seat_policy = p.seat_policy, auto_assign_seat = p.auto_assign_seat,
            grace_until = p.grace_until,
            status = CASE WHEN p.expires_at <= CAST($2 AS TIMESTAMPTZ) THEN 'expired' ELSE p.status END,
            request_no = p.request_no, idempotency_key = p.idempotency_key,
            version = ms.version + 1, updated_at = CAST($2 AS TIMESTAMPTZ)
        FROM (SELECT * FROM jsonb_populate_record(NULL::membership_subscription, CAST($3 AS JSONB))) p
        WHERE ms.tenant_id = CAST($1 AS TEXT) AND ms.id = CAST($4 AS TEXT)
          AND p.owner_user_id = ms.owner_user_id AND p.tenant_id = ms.tenant_id
        "#
    ).bind(subject.tenant_id).bind(&now).bind(previous).bind(subscription_id).execute(&mut **tx).await
    .map_err(|error| crate::postgres::store_error("failed to restore membership subscription before renewal", error))?;
    let row = sqlx::query(
        "SELECT COALESCE(current_period_id, '') AS period_id FROM membership_subscription WHERE tenant_id = CAST($1 AS TEXT) AND id = $2"
    ).bind(subject.tenant_id).bind(subscription_id).fetch_one(&mut **tx).await
    .map_err(|error| crate::postgres::store_error("failed to load restored membership period", error))?;
    let restored_period_id = string_cell(&row, "period_id");
    if !restored_period_id.is_empty() {
        sqlx::query(
            "UPDATE membership_period SET status = CASE WHEN ends_at <= CAST($2 AS TIMESTAMPTZ) THEN 'expired' ELSE 'active' END, updated_at = CAST($2 AS TIMESTAMPTZ) WHERE tenant_id = CAST($1 AS TEXT) AND subscription_id = $3 AND id = $4"
        ).bind(subject.tenant_id).bind(&now).bind(subscription_id).bind(restored_period_id).execute(&mut **tx).await
        .map_err(|error| crate::postgres::store_error("failed to restore previous membership period", error))?;
    }
    // A refunded renewal returns the subscription to its previous term. The
    // licensed seat total and occupied counter are deliberately NOT copied from
    // the snapshot: a later `add_seats` order or seat assignment must not be
    // overwritten by an older projection. If the restored previous term is
    // already expired, suspended seat placeholders replace active assignments
    // so an inactive subscription never leaves usable active seats behind.
    let restored = sqlx::query(
        "SELECT status, subject_type FROM membership_subscription WHERE tenant_id = CAST($1 AS TEXT) AND id = CAST($2 AS TEXT)",
    )
    .bind(subject.tenant_id)
    .bind(subscription_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(|error| crate::postgres::store_error("failed to load restored subscription lifecycle", error))?;
    if string_cell(&restored, "subject_type") == "organization"
        && !matches!(
            string_cell(&restored, "status").as_str(),
            "active" | "grace_period" | "pending_activation"
        )
    {
        let ids = vec![subscription_id.to_owned()];
        crate::postgres::suspend_active_team_seats(tx, &ids, &now).await?;
    }
    Ok(())
}

async fn remove_purchased_seats(
    tx: &mut Transaction<'_, Postgres>,
    subject: AppMembershipSubject,
    snapshot: &MembershipPurchaseFulfillmentSnapshot,
) -> AppMembershipResult<()> {
    let subscription_id = snapshot
        .subscription_id
        .as_deref()
        .ok_or_else(|| CommerceServiceError::invalid_state("membership subscription is missing"))?;
    let result = sqlx::query(
        r#"
        UPDATE membership_subscription
        SET seats_purchased = seats_purchased - $2, version = version + 1, updated_at = CAST($3 AS TIMESTAMPTZ)
        WHERE tenant_id = CAST($1 AS TEXT) AND id = $4
          AND seats_purchased - $2 >= 1 AND seats_purchased - $2 >= seats_used
        "#
    ).bind(subject.tenant_id).bind(snapshot.seats).bind(current_timestamp_string()).bind(subscription_id).execute(&mut **tx).await
    .map_err(|error| crate::postgres::store_error("failed to remove refunded membership seats", error))?;
    if result.rows_affected() != 1 {
        return Err(CommerceServiceError::conflict(
            "refunded seats are occupied or would leave no licensed seats",
        ));
    }
    Ok(())
}

fn map_snapshot(
    row: &sqlx::postgres::PgRow,
) -> AppMembershipResult<MembershipPurchaseFulfillmentSnapshot> {
    let grant_ids: serde_json::Value = row.try_get("grant_ids").map_err(|_| {
        CommerceServiceError::invalid_state("membership fulfillment grants are invalid")
    })?;
    let grant_ids = serde_json::from_value(grant_ids).map_err(|_| {
        CommerceServiceError::invalid_state("membership fulfillment grants are invalid")
    })?;
    let previous: Option<serde_json::Value> =
        row.try_get("previous_subscription_json").map_err(|_| {
            CommerceServiceError::invalid_state(
                "membership previous subscription snapshot is invalid",
            )
        })?;
    Ok(MembershipPurchaseFulfillmentSnapshot {
        tenant_id: required_identity_integer(row, "tenant_id")?,
        organization_id: required_identity_integer(row, "organization_id")?,
        owner_user_id: required_identity_integer(row, "owner_user_id")?,
        order_id: required_text(row, "order_id")?,
        order_no: required_text(row, "order_no")?,
        action: required_text(row, "action")?,
        package_id: required_integer(row, "package_id")?,
        seats: required_integer(row, "seats")?,
        paid_amount: required_integer(row, "paid_amount")?,
        currency_code: required_text(row, "currency_code")?,
        subscription_id: row.try_get("subscription_id").map_err(|_| {
            CommerceServiceError::invalid_state("membership fulfillment subscription is invalid")
        })?,
        period_id: row.try_get("period_id").map_err(|_| {
            CommerceServiceError::invalid_state("membership fulfillment period is invalid")
        })?,
        grant_ids,
        previous_subscription_json: previous.map(|value| value.to_string()),
        request_no: required_text(row, "request_no")?,
        idempotency_key: required_text(row, "idempotency_key")?,
        paid_at: required_text(row, "paid_at")?,
    })
}

fn required_text(row: &sqlx::postgres::PgRow, name: &str) -> AppMembershipResult<String> {
    row.try_get(name).map_err(|_| {
        CommerceServiceError::invalid_state(format!("membership refund field {name} is invalid"))
    })
}

fn required_integer(row: &sqlx::postgres::PgRow, name: &str) -> AppMembershipResult<i64> {
    row.try_get(name).map_err(|_| {
        CommerceServiceError::invalid_state(format!("membership refund field {name} is invalid"))
    })
}

fn required_identity_integer(row: &sqlx::postgres::PgRow, name: &str) -> AppMembershipResult<i64> {
    required_text(row, name)?.parse().map_err(|_| {
        CommerceServiceError::invalid_state(format!("membership refund field {name} is invalid"))
    })
}

pub(crate) fn string_cell(row: &sqlx::postgres::PgRow, name: &str) -> String {
    row.try_get::<String, _>(name).unwrap_or_default()
}

impl MembershipPurchaseRefundPort for PostgresCommerceMembershipStore {
    fn compensate_paid_purchase<'a>(
        &'a self,
        command: CompensateMembershipPurchaseCommand,
    ) -> crate::MembershipPurchaseRefundFuture<'a> {
        let pool = self.pool.clone();
        Box::pin(async move { compensate_paid_purchase(&pool, command).await })
    }
}

pub(crate) fn integer_cell(row: &sqlx::postgres::PgRow, name: &str) -> i64 {
    row.try_get::<i64, _>(name).unwrap_or_default()
}
