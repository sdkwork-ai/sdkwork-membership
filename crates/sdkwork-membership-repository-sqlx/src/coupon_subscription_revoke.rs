use std::collections::BTreeMap;

use sqlx::{PgPool, Postgres, Transaction};

use crate::coupon_subscription_revoke_types::{
    evaluate_coupon_subscription_revocation, CouponSubscriptionRevocationState,
};
use crate::purchase_refund::{integer_cell, string_cell};
use crate::shared::{
    current_timestamp_string, parse_coupon_subscription_quota_policy, stable_membership_i64_id,
};
use crate::{
    AppMembershipResult, MembershipCouponSubscriptionRevokePort, PostgresCommerceMembershipStore,
    RevokeCouponSubscriptionCommand, RevokeCouponSubscriptionOutcome,
};
use sdkwork_contract_service::CommerceServiceError;

/// Revoke a coupon-granted (zero-amount) subscription and exactly the
/// entitlement grants its internal purchase created.
///
/// One PostgreSQL transaction:
///
/// 1. Serialize on `(tenant, order)` and resolve the subscription/period rows
///    the order reserved, plus the coupon quota snapshot (`grant_policy`) that
///    proves the reservation is a coupon grant rather than a paid purchase.
/// 2. Cancel the subscription/period and revoke exactly that period's grants,
///    debiting only their unconsumed quantities from their entitlement
///    accounts. Unrelated paid seat subscriptions are never touched.
/// 3. Append the membership-owned `coupon_subscription_revoke` audit row.
/// 4. Record the outcome on `membership_coupon_subscription_revocation` so a
///    replay by idempotency key or by `(tenant, order)` returns it unchanged.
/// 5. Fail closed with a typed conflict for every non-revocable shape.
pub(crate) async fn revoke_coupon_subscription(
    pool: &PgPool,
    command: RevokeCouponSubscriptionCommand,
) -> AppMembershipResult<RevokeCouponSubscriptionOutcome> {
    validate_revocation(&command)?;
    let fingerprint = command.fingerprint()?;
    let order_id = command.order_id.trim().to_owned();
    let mut tx = pool.begin().await.map_err(|error| {
        crate::postgres::store_error(
            "failed to begin membership coupon subscription revocation",
            error,
        )
    })?;
    lock_order(&mut tx, command.subject.tenant_id, &order_id).await?;

    // Order-scoped replay wins over a new idempotency key: a second caller for
    // the same order observes the recorded outcome instead of re-deriving it.
    if let Some(row) =
        load_revocation_by_order(&mut tx, command.subject.tenant_id, &order_id).await?
    {
        let outcome = replay_revocation(&row, &command)?;
        tx.commit().await.map_err(|error| {
            crate::postgres::store_error(
                "failed to commit membership coupon revocation replay",
                error,
            )
        })?;
        return Ok(outcome);
    }
    // The idempotency key must never be repurposed for a different order.
    if let Some(other_order) = load_revocation_order_by_idempotency(&mut tx, &command).await? {
        return Err(CommerceServiceError::conflict(format!(
            "membership coupon revocation idempotency key was already used for order {other_order}"
        )));
    }

    let snapshot = load_coupon_subscription_for_update(&mut tx, &command, &order_id).await?;
    let grants = load_coupon_grants_for_update(&mut tx, &snapshot).await?;
    let consumed_grant_count = count_consumed_grants(&mut tx, snapshot.tenant_id, &grants).await?;
    let paid_refund_compensated =
        load_paid_refund_compensated(&mut tx, snapshot.tenant_id, &order_id).await?;
    let coupon_granted = grants
        .iter()
        .any(|grant| grant.coupon_order_id.as_deref() == Some(order_id.as_str()));
    evaluate_coupon_subscription_revocation(
        &order_id,
        &CouponSubscriptionRevocationState {
            subscription_status: snapshot.subscription_status.clone(),
            subscription_source_order_id: snapshot.subscription_source_order_id.clone(),
            coupon_granted,
            grant_count: i64::try_from(grants.len()).unwrap_or(i64::MAX),
            cancelled_grant_count: i64::try_from(
                grants
                    .iter()
                    .filter(|grant| grant.status == "cancelled")
                    .count(),
            )
            .unwrap_or(i64::MAX),
            consumed_grant_count,
            paid_refund_compensated,
        },
    )?;

    let receipt_id = claim_revocation(&mut tx, &command, &fingerprint).await?;
    let revoked_grant_count =
        revoke_grants(&mut tx, &command, &snapshot, &receipt_id, &grants).await?;
    cancel_coupon_subscription(&mut tx, &snapshot).await?;
    let now = current_timestamp_string();
    complete_revocation(
        &mut tx,
        &command,
        &snapshot,
        &grants,
        &receipt_id,
        revoked_grant_count,
        &now,
    )
    .await?;
    append_revocation_audit(
        &mut tx,
        &command,
        &snapshot,
        &grants,
        &receipt_id,
        revoked_grant_count,
        &now,
    )
    .await?;
    tx.commit().await.map_err(|error| {
        crate::postgres::store_error(
            "failed to commit membership coupon subscription revocation",
            error,
        )
    })?;
    Ok(RevokeCouponSubscriptionOutcome {
        accepted: true,
        replayed: false,
        fulfillment_status: "revoked".to_owned(),
        revocation_id: receipt_id,
        subscription_id: snapshot.subscription_id,
        revoked_grant_count,
    })
}

fn validate_revocation(command: &RevokeCouponSubscriptionCommand) -> AppMembershipResult<()> {
    if command.subject.tenant_id <= 0
        || command.subject.user_id <= 0
        || command.subject.organization_id < 0
    {
        return Err(CommerceServiceError::validation(
            "membership coupon revocation subject is invalid",
        ));
    }
    for (value, name) in [
        (&command.order_id, "order id"),
        (&command.request_no, "request number"),
        (&command.idempotency_key, "idempotency key"),
        (&command.reason, "reason"),
    ] {
        if value.trim().is_empty() {
            return Err(CommerceServiceError::validation(format!(
                "membership coupon revocation {name} is required"
            )));
        }
    }
    if command.reason.trim().len() > 256 {
        return Err(CommerceServiceError::validation(
            "membership coupon revocation reason is too long",
        ));
    }
    Ok(())
}

async fn lock_order(
    tx: &mut Transaction<'_, Postgres>,
    tenant_id: i64,
    order_id: &str,
) -> AppMembershipResult<()> {
    let key = stable_membership_i64_id(&format!(
        "membership-coupon-revoke:{}:{}",
        tenant_id,
        order_id.trim()
    ));
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(key)
        .execute(&mut **tx)
        .await
        .map_err(|error| {
            crate::postgres::store_error("failed to lock membership coupon revocation", error)
        })?;
    Ok(())
}

/// Membership rows an order reserved. For a coupon grant these are the
/// zero-amount purchase's subscription and its single reserved period.
struct CouponSubscriptionSnapshot {
    tenant_id: i64,
    subscription_id: String,
    subscription_status: String,
    subscription_source_order_id: String,
    period_id: String,
}

async fn load_coupon_subscription_for_update(
    tx: &mut Transaction<'_, Postgres>,
    command: &RevokeCouponSubscriptionCommand,
    order_id: &str,
) -> AppMembershipResult<CouponSubscriptionSnapshot> {
    let row = sqlx::query(
        r#"
        SELECT ms.id AS subscription_id, ms.status AS subscription_status,
               COALESCE(ms.source_order_id, '') AS subscription_source_order_id,
               mp.id AS period_id
        FROM membership_period mp
        JOIN membership_subscription ms
          ON ms.tenant_id = mp.tenant_id
         AND ms.id = mp.subscription_id
        WHERE mp.tenant_id = CAST($1 AS TEXT)
          AND mp.source_order_id = $2
          AND ms.owner_user_id = CAST($3 AS TEXT)
          AND (ms.organization_id = '0' OR ms.organization_id = CAST($4 AS TEXT))
        ORDER BY mp.created_at DESC, mp.id DESC
        LIMIT 1
        FOR UPDATE OF ms, mp
        "#,
    )
    .bind(command.subject.tenant_id)
    .bind(order_id)
    .bind(command.subject.user_id)
    .bind(command.subject.organization_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|error| {
        crate::postgres::store_error("failed to load coupon subscription for revocation", error)
    })?
    .ok_or_else(|| {
        CommerceServiceError::conflict(
            "membership coupon subscription fulfillment is unavailable for the order",
        )
    })?;
    Ok(CouponSubscriptionSnapshot {
        tenant_id: command.subject.tenant_id,
        subscription_id: string_cell(&row, "subscription_id"),
        subscription_status: string_cell(&row, "subscription_status"),
        subscription_source_order_id: string_cell(&row, "subscription_source_order_id"),
        period_id: string_cell(&row, "period_id"),
    })
}

/// One entitlement grant created by the coupon order's period.
struct RevocableGrant {
    id: String,
    benefit_id: String,
    subject_id: String,
    status: String,
    quantity: i64,
    /// `grant_policy.couponOrderId` when the grant carries a valid coupon
    /// snapshot; `None` for plan-granted (paid) entitlements.
    coupon_order_id: Option<String>,
    account_id: String,
    balance: i64,
}

async fn load_coupon_grants_for_update(
    tx: &mut Transaction<'_, Postgres>,
    snapshot: &CouponSubscriptionSnapshot,
) -> AppMembershipResult<Vec<RevocableGrant>> {
    let rows = sqlx::query(
        r#"
        SELECT g.id, g.benefit_id, g.subject_id, g.status,
               CAST(g.granted_quantity AS BIGINT) AS granted_quantity,
               COALESCE(g.grant_policy, '') AS grant_policy,
               a.id AS account_id, CAST(a.balance AS BIGINT) AS balance
        FROM membership_entitlement_grant g
        JOIN membership_entitlement_account a
          ON a.tenant_id = g.tenant_id
         AND a.subject_type = g.subject_type
         AND a.subject_id = g.subject_id
         AND a.benefit_id = g.benefit_id
        WHERE g.tenant_id = CAST($1 AS TEXT)
          AND g.source_type = 'membership_subscription'
          AND g.source_id = $2
          AND g.period_id = $3
        ORDER BY g.id
        FOR UPDATE OF g, a
        "#,
    )
    .bind(snapshot.tenant_id)
    .bind(&snapshot.subscription_id)
    .bind(&snapshot.period_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(|error| {
        crate::postgres::store_error("failed to load coupon revocation grants", error)
    })?;
    let mut grants = Vec::with_capacity(rows.len());
    for row in &rows {
        let policy = string_cell(row, "grant_policy");
        let coupon_order_id = parse_coupon_subscription_quota_policy(&policy)
            .ok()
            .map(|policy| policy.coupon_order_id.trim().to_owned());
        grants.push(RevocableGrant {
            id: string_cell(row, "id"),
            benefit_id: string_cell(row, "benefit_id"),
            subject_id: string_cell(row, "subject_id"),
            status: string_cell(row, "status"),
            quantity: integer_cell(row, "granted_quantity").max(0),
            coupon_order_id,
            account_id: string_cell(row, "account_id"),
            balance: integer_cell(row, "balance").max(0),
        });
    }
    Ok(grants)
}

async fn count_consumed_grants(
    tx: &mut Transaction<'_, Postgres>,
    tenant_id: i64,
    grants: &[RevocableGrant],
) -> AppMembershipResult<i64> {
    if grants.is_empty() {
        return Ok(0);
    }
    let grant_ids = grants
        .iter()
        .map(|grant| grant.id.clone())
        .collect::<Vec<_>>();
    sqlx::query_scalar::<_, i64>(
        r#"
        SELECT COUNT(DISTINCT grant_id)
        FROM membership_entitlement_ledger_entry
        WHERE tenant_id = CAST($1 AS TEXT)
          AND direction = 'debit'
          AND grant_id = ANY(CAST($2 AS TEXT[]))
        "#,
    )
    .bind(tenant_id)
    .bind(grant_ids)
    .fetch_one(&mut **tx)
    .await
    .map_err(|error| {
        crate::postgres::store_error("failed to inspect coupon grant consumption", error)
    })
}

async fn load_paid_refund_compensated(
    tx: &mut Transaction<'_, Postgres>,
    tenant_id: i64,
    order_id: &str,
) -> AppMembershipResult<bool> {
    sqlx::query_scalar::<_, bool>(
        r#"
        SELECT EXISTS(
            SELECT 1 FROM membership_purchase_refund_receipt
            WHERE tenant_id = CAST($1 AS TEXT) AND order_id = $2 AND status = 'compensated'
        )
        "#,
    )
    .bind(tenant_id)
    .bind(order_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(|error| {
        crate::postgres::store_error("failed to inspect prior membership purchase refund", error)
    })
}

async fn load_revocation_by_order(
    tx: &mut Transaction<'_, Postgres>,
    tenant_id: i64,
    order_id: &str,
) -> AppMembershipResult<Option<sqlx::postgres::PgRow>> {
    sqlx::query(
        r#"
        SELECT id, status, organization_id, owner_user_id, subscription_id,
               CAST(revoked_grant_count AS BIGINT) AS revoked_grant_count
        FROM membership_coupon_subscription_revocation
        WHERE tenant_id = CAST($1 AS TEXT) AND order_id = $2
        FOR UPDATE
        "#,
    )
    .bind(tenant_id)
    .bind(order_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|error| {
        crate::postgres::store_error("failed to load membership coupon revocation", error)
    })
}

async fn load_revocation_order_by_idempotency(
    tx: &mut Transaction<'_, Postgres>,
    command: &RevokeCouponSubscriptionCommand,
) -> AppMembershipResult<Option<String>> {
    sqlx::query_scalar::<_, String>(
        r#"
        SELECT order_id FROM membership_coupon_subscription_revocation
        WHERE tenant_id = CAST($1 AS TEXT) AND idempotency_key = $2
        LIMIT 1
        "#,
    )
    .bind(command.subject.tenant_id)
    .bind(command.idempotency_key.trim())
    .fetch_optional(&mut **tx)
    .await
    .map_err(|error| {
        crate::postgres::store_error("failed to inspect coupon revocation idempotency key", error)
    })
}

fn replay_revocation(
    row: &sqlx::postgres::PgRow,
    command: &RevokeCouponSubscriptionCommand,
) -> AppMembershipResult<RevokeCouponSubscriptionOutcome> {
    if string_cell(row, "status") != "revoked" {
        return Err(CommerceServiceError::conflict(
            "membership coupon revocation is still in progress",
        ));
    }
    let organization_id = string_cell(row, "organization_id")
        .parse::<i64>()
        .unwrap_or(-1);
    let owner_user_id = string_cell(row, "owner_user_id")
        .parse::<i64>()
        .unwrap_or(-1);
    if organization_id != command.subject.organization_id
        || owner_user_id != command.subject.user_id
    {
        return Err(CommerceServiceError::not_found(
            "membership coupon revocation was not found for this subject",
        ));
    }
    Ok(RevokeCouponSubscriptionOutcome {
        accepted: true,
        replayed: true,
        fulfillment_status: "revoked".to_owned(),
        revocation_id: string_cell(row, "id"),
        subscription_id: string_cell(row, "subscription_id"),
        revoked_grant_count: integer_cell(row, "revoked_grant_count").max(0),
    })
}

async fn claim_revocation(
    tx: &mut Transaction<'_, Postgres>,
    command: &RevokeCouponSubscriptionCommand,
    fingerprint: &str,
) -> AppMembershipResult<String> {
    let now = current_timestamp_string();
    sqlx::query_scalar::<_, String>(
        r#"
        INSERT INTO membership_coupon_subscription_revocation
            (id, tenant_id, organization_id, owner_user_id, order_id, reason,
             request_no, idempotency_key, request_fingerprint, status,
             created_at, updated_at)
        VALUES
            ($1, CAST($2 AS TEXT), CAST($3 AS TEXT), CAST($4 AS TEXT), $5, $6,
             $7, $8, $9, 'revoking', CAST($10 AS TIMESTAMPTZ), CAST($10 AS TIMESTAMPTZ))
        RETURNING id
        "#,
    )
    .bind(crate::entity_id::next_snowflake_id())
    .bind(command.subject.tenant_id)
    .bind(command.subject.organization_id)
    .bind(command.subject.user_id)
    .bind(command.order_id.trim())
    .bind(command.reason.trim())
    .bind(command.request_no.trim())
    .bind(command.idempotency_key.trim())
    .bind(fingerprint)
    .bind(&now)
    .fetch_one(&mut **tx)
    .await
    .map_err(|error| {
        if error
            .as_database_error()
            .is_some_and(|database| database.is_unique_violation())
        {
            CommerceServiceError::conflict(
                "membership coupon revocation identity was already claimed",
            )
        } else {
            crate::postgres::store_error("failed to claim membership coupon revocation", error)
        }
    })
}

/// Cancel exactly the grants the coupon period created and debit their
/// unconsumed quantity from their own entitlement accounts.
async fn revoke_grants(
    tx: &mut Transaction<'_, Postgres>,
    command: &RevokeCouponSubscriptionCommand,
    snapshot: &CouponSubscriptionSnapshot,
    receipt_id: &str,
    grants: &[RevocableGrant],
) -> AppMembershipResult<i64> {
    let now = current_timestamp_string();
    // A benefit account can be shared by several grants/subscriptions, so the
    // ledger's balance_after must follow a running balance per account rather
    // than re-reading a stale snapshot per grant.
    let mut balances: BTreeMap<String, i64> = BTreeMap::new();
    for grant in grants {
        balances
            .entry(grant.account_id.clone())
            .or_insert(grant.balance);
    }
    let mut revoked = 0_i64;
    for grant in grants {
        sqlx::query(
            r#"
            UPDATE membership_entitlement_grant
            SET status = 'cancelled', updated_at = CAST($2 AS TIMESTAMPTZ)
            WHERE id = $1 AND tenant_id = CAST($3 AS TEXT) AND status <> 'cancelled'
            "#,
        )
        .bind(&grant.id)
        .bind(&now)
        .bind(snapshot.tenant_id)
        .execute(&mut **tx)
        .await
        .map_err(|error| {
            crate::postgres::store_error("failed to cancel coupon entitlement grant", error)
        })?;
        revoked += 1;
        if grant.quantity == 0 {
            continue;
        }
        let balance = balances
            .get(&grant.account_id)
            .copied()
            .unwrap_or(grant.balance);
        let new_balance = balance - grant.quantity;
        if new_balance < 0 {
            return Err(CommerceServiceError::conflict(
                "coupon subscription entitlement account has insufficient unconsumed balance",
            ));
        }
        let updated = sqlx::query(
            r#"
            UPDATE membership_entitlement_account
            SET total_granted = CAST(CAST(total_granted AS BIGINT) - $1 AS TEXT),
                balance = CAST(CAST(balance AS BIGINT) - $1 AS TEXT),
                status = CASE
                    WHEN CAST(total_granted AS BIGINT) - $1 = 0 THEN 'cancelled'
                    ELSE status
                END,
                version = version + 1,
                updated_at = CAST($2 AS TIMESTAMPTZ)
            WHERE id = $3
              AND tenant_id = CAST($4 AS TEXT)
              AND CAST(total_granted AS BIGINT) >= $1
              AND CAST(balance AS BIGINT) >= $1
            "#,
        )
        .bind(grant.quantity)
        .bind(&now)
        .bind(&grant.account_id)
        .bind(snapshot.tenant_id)
        .execute(&mut **tx)
        .await
        .map_err(|error| {
            crate::postgres::store_error(
                "failed to debit revoked coupon entitlement account",
                error,
            )
        })?;
        if updated.rows_affected() != 1 {
            return Err(CommerceServiceError::conflict(
                "coupon subscription entitlement account has insufficient unconsumed balance",
            ));
        }
        balances.insert(grant.account_id.clone(), new_balance);
        let credit_ledger_id = sqlx::query_scalar::<_, String>(
            r#"
            SELECT id FROM membership_entitlement_ledger_entry
            WHERE tenant_id = CAST($1 AS TEXT) AND grant_id = $2 AND direction = 'credit'
            ORDER BY created_at, id
            LIMIT 1
            "#,
        )
        .bind(snapshot.tenant_id)
        .bind(&grant.id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(|error| {
            crate::postgres::store_error("failed to load coupon grant credit ledger", error)
        })?;
        let ledger_id = format!("{receipt_id}-grant-{}", grant.id);
        sqlx::query(
            r#"
            INSERT INTO membership_entitlement_ledger_entry
                (id, tenant_id, organization_id, ledger_no, account_id, grant_id, benefit_id,
                 subject_type, subject_id, direction, amount, balance_after, business_type,
                 source_type, source_id, request_no, idempotency_key, reversed_ledger_id,
                 occurred_at, created_at)
            VALUES
                ($1, CAST($2 AS TEXT), CAST($3 AS TEXT), $1, $4, $5, $6, 'user', CAST($7 AS TEXT),
                 'debit', CAST($8 AS TEXT), CAST($9 AS TEXT), 'membership_coupon_revoke',
                 'membership_coupon_subscription_revocation', $10, $11, $12, $13,
                 CAST($14 AS TIMESTAMPTZ), CAST($14 AS TIMESTAMPTZ))
            "#,
        )
        .bind(&ledger_id)
        .bind(snapshot.tenant_id)
        .bind(command.subject.organization_id)
        .bind(&grant.account_id)
        .bind(&grant.id)
        .bind(&grant.benefit_id)
        .bind(&grant.subject_id)
        .bind(grant.quantity)
        .bind(new_balance)
        .bind(receipt_id)
        .bind(command.request_no.trim())
        .bind(command.idempotency_key.trim())
        .bind(credit_ledger_id)
        .bind(&now)
        .execute(&mut **tx)
        .await
        .map_err(|error| {
            crate::postgres::store_error("failed to append coupon revocation ledger", error)
        })?;
    }
    // Recompute only the accounts this revocation touched, from their remaining
    // non-cancelled grants, so a shared account keeps its other subscriptions.
    let mut account_ids = grants
        .iter()
        .map(|grant| grant.account_id.clone())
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
        .bind(snapshot.tenant_id)
        .bind(&now)
        .bind(&account_id)
        .execute(&mut **tx)
        .await
        .map_err(|error| {
            crate::postgres::store_error("failed to recompute revoked coupon entitlement account", error)
        })?;
    }
    Ok(revoked)
}

async fn cancel_coupon_subscription(
    tx: &mut Transaction<'_, Postgres>,
    snapshot: &CouponSubscriptionSnapshot,
) -> AppMembershipResult<()> {
    let now = current_timestamp_string();
    let updated = sqlx::query(
        r#"
        UPDATE membership_subscription
        SET status = 'cancelled', seats_used = 0, version = version + 1,
            updated_at = CAST($3 AS TIMESTAMPTZ)
        WHERE tenant_id = CAST($1 AS TEXT) AND id = $2 AND status <> 'cancelled'
        "#,
    )
    .bind(snapshot.tenant_id)
    .bind(&snapshot.subscription_id)
    .bind(&now)
    .execute(&mut **tx)
    .await
    .map_err(|error| crate::postgres::store_error("failed to cancel coupon subscription", error))?;
    if updated.rows_affected() != 1 {
        return Err(CommerceServiceError::conflict(
            "coupon subscription could not be cancelled",
        ));
    }
    sqlx::query(
        r#"
        UPDATE membership_period
        SET status = 'cancelled', updated_at = CAST($3 AS TIMESTAMPTZ)
        WHERE tenant_id = CAST($1 AS TEXT) AND id = $2 AND status <> 'cancelled'
        "#,
    )
    .bind(snapshot.tenant_id)
    .bind(&snapshot.period_id)
    .bind(&now)
    .execute(&mut **tx)
    .await
    .map_err(|error| {
        crate::postgres::store_error("failed to cancel coupon subscription period", error)
    })?;
    Ok(())
}

async fn complete_revocation(
    tx: &mut Transaction<'_, Postgres>,
    command: &RevokeCouponSubscriptionCommand,
    snapshot: &CouponSubscriptionSnapshot,
    grants: &[RevocableGrant],
    receipt_id: &str,
    revoked_grant_count: i64,
    now: &str,
) -> AppMembershipResult<()> {
    let grant_ids = grants
        .iter()
        .map(|grant| grant.id.clone())
        .collect::<Vec<_>>();
    let updated = sqlx::query(
        r#"
        UPDATE membership_coupon_subscription_revocation
        SET subscription_id = $2, period_id = $3, grant_ids = $4::JSONB,
            revoked_grant_count = $5, status = 'revoked',
            revoked_at = CAST($6 AS TIMESTAMPTZ), updated_at = CAST($6 AS TIMESTAMPTZ)
        WHERE id = $1 AND tenant_id = CAST($7 AS TEXT) AND status = 'revoking'
        "#,
    )
    .bind(receipt_id)
    .bind(&snapshot.subscription_id)
    .bind(&snapshot.period_id)
    .bind(serde_json::to_string(&grant_ids).map_err(|_| {
        CommerceServiceError::invalid_state("failed to serialize membership coupon revoked grants")
    })?)
    .bind(revoked_grant_count)
    .bind(now)
    .bind(command.subject.tenant_id)
    .execute(&mut **tx)
    .await
    .map_err(|error| {
        crate::postgres::store_error("failed to complete membership coupon revocation", error)
    })?;
    if updated.rows_affected() != 1 {
        return Err(CommerceServiceError::invalid_state(
            "membership coupon revocation receipt is unavailable",
        ));
    }
    Ok(())
}

async fn append_revocation_audit(
    tx: &mut Transaction<'_, Postgres>,
    command: &RevokeCouponSubscriptionCommand,
    snapshot: &CouponSubscriptionSnapshot,
    grants: &[RevocableGrant],
    receipt_id: &str,
    revoked_grant_count: i64,
    now: &str,
) -> AppMembershipResult<()> {
    let grant_ids = grants
        .iter()
        .map(|grant| grant.id.clone())
        .collect::<Vec<_>>();
    sqlx::query(
        r#"
        INSERT INTO membership_change_log
            (id, uuid, tenant_id, organization_id, subscription_id, user_id, action,
             from_status, to_status, from_plan_id, operator_id, operator_type, reason,
             metadata, created_at)
        VALUES
            ($1, $2, $3, $4, $5, $6,
             'coupon_subscription_revoke', NULL, 'cancelled', NULL, $6, 'user', $7,
             $8::JSONB, CAST($9 AS TIMESTAMPTZ))
        "#,
    )
    .bind(stable_membership_i64_id(&format!(
        "membership-coupon-revoke-audit:{}:{}",
        command.subject.tenant_id,
        command.order_id.trim()
    )))
    .bind(sdkwork_utils_rust::uuid())
    .bind(command.subject.tenant_id)
    .bind(command.subject.organization_id)
    .bind(stable_membership_i64_id(&snapshot.subscription_id))
    .bind(command.subject.user_id)
    .bind(command.reason.trim())
    .bind(
        serde_json::json!({
            "orderId": command.order_id.trim(),
            "orderNo": command.request_no.trim(),
            "requestNo": command.request_no.trim(),
            "subscriptionId": snapshot.subscription_id,
            "periodId": snapshot.period_id,
            "grantIds": grant_ids,
            "revokedGrantCount": revoked_grant_count,
            "revocationId": receipt_id,
            "reason": command.reason.trim(),
        })
        .to_string(),
    )
    .bind(now)
    .execute(&mut **tx)
    .await
    .map_err(|error| {
        crate::postgres::store_error("failed to audit membership coupon revocation", error)
    })?;
    Ok(())
}

impl MembershipCouponSubscriptionRevokePort for PostgresCommerceMembershipStore {
    fn revoke_coupon_subscription<'a>(
        &'a self,
        command: RevokeCouponSubscriptionCommand,
    ) -> crate::CouponSubscriptionRevokeFuture<'a> {
        let pool = self.pool.clone();
        Box::pin(async move { revoke_coupon_subscription(&pool, command).await })
    }
}
