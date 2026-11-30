use std::future::Future;
use std::pin::Pin;

use sdkwork_contract_service::CommerceServiceError;
use serde::Serialize;

use crate::{AppMembershipResult, AppMembershipSubject};

/// Revoke a coupon-granted (zero-amount) membership subscription and exactly
/// the entitlement grants its internal purchase created.
///
/// The three identity fields are carried by [`AppMembershipSubject`] so the
/// command mirrors [`crate::CompensateMembershipPurchaseCommand`]; the order
/// integration crate maps the raw tenant/organization/owner strings onto that
/// subject before calling.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RevokeCouponSubscriptionCommand {
    pub subject: AppMembershipSubject,
    pub order_id: String,
    pub request_no: String,
    pub idempotency_key: String,
    pub reason: String,
}

/// Recorded outcome of a coupon subscription revocation.
///
/// `replayed` is `true` when the order (or the idempotency key) was already
/// revoked and the recorded outcome is returned instead of acting again.
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RevokeCouponSubscriptionOutcome {
    pub accepted: bool,
    pub replayed: bool,
    pub fulfillment_status: String,
    pub revocation_id: String,
    pub subscription_id: String,
    pub revoked_grant_count: i64,
}

impl RevokeCouponSubscriptionCommand {
    pub(crate) fn fingerprint(&self) -> AppMembershipResult<String> {
        serde_json::to_string(&serde_json::json!({
            "tenantId": self.subject.tenant_id,
            "organizationId": self.subject.organization_id,
            "ownerUserId": self.subject.user_id,
            "orderId": self.order_id.trim(),
            "requestNo": self.request_no.trim(),
            "idempotencyKey": self.idempotency_key.trim(),
            "reason": self.reason.trim(),
        }))
        .map_err(|_| {
            CommerceServiceError::invalid_state(
                "failed to serialize membership coupon revocation request",
            )
        })
    }
}

/// Resolved facts about the membership rows an order created.
///
/// Kept free of database types so the revoke decision matrix is unit-testable
/// without a live PostgreSQL connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CouponSubscriptionRevocationState {
    pub subscription_status: String,
    pub subscription_source_order_id: String,
    pub coupon_granted: bool,
    pub grant_count: i64,
    pub cancelled_grant_count: i64,
    pub consumed_grant_count: i64,
    pub paid_refund_compensated: bool,
}

/// Fail-closed decision matrix for [`CouponSubscriptionRevocationState`].
///
/// A coupon subscription may be revoked only when the order still owns the
/// subscription, the subscription was proven coupon-granted, and every grant it
/// created is still revocable (not cancelled, not consumed). Everything else is
/// a typed conflict so the order refund workflow never partially reverses an
/// order it cannot reverse exactly.
pub(crate) fn evaluate_coupon_subscription_revocation(
    order_id: &str,
    state: &CouponSubscriptionRevocationState,
) -> AppMembershipResult<()> {
    if state.paid_refund_compensated {
        return Err(CommerceServiceError::conflict(
            "coupon subscription order was already compensated as a paid purchase refund",
        ));
    }
    if state.subscription_source_order_id != order_id.trim() {
        return Err(CommerceServiceError::conflict(
            "a later membership order superseded the coupon subscription",
        ));
    }
    if state.subscription_status == "cancelled" {
        return Err(CommerceServiceError::conflict(
            "coupon subscription was already cancelled without a coupon revocation record",
        ));
    }
    if !state.coupon_granted {
        return Err(CommerceServiceError::conflict(
            "membership subscription was not created by a coupon grant",
        ));
    }
    if state.grant_count == 0 {
        return Err(CommerceServiceError::conflict(
            "coupon subscription created no entitlement grants to revoke",
        ));
    }
    if state.cancelled_grant_count > 0 {
        return Err(CommerceServiceError::conflict(
            "coupon subscription entitlement grant was already revoked",
        ));
    }
    if state.consumed_grant_count > 0 {
        return Err(CommerceServiceError::conflict(
            "coupon subscription entitlement was consumed and cannot be revoked automatically",
        ));
    }
    Ok(())
}

pub type CouponSubscriptionRevokeFuture<'a> =
    Pin<Box<dyn Future<Output = AppMembershipResult<RevokeCouponSubscriptionOutcome>> + Send + 'a>>;

/// Membership-owned coupon subscription revocation port.
///
/// The order refund workflow calls this inside its refund transaction boundary:
/// the returned future is one membership transaction that either revokes the
/// subscription and its grants completely or writes nothing.
pub trait MembershipCouponSubscriptionRevokePort: Send + Sync {
    fn revoke_coupon_subscription<'a>(
        &'a self,
        command: RevokeCouponSubscriptionCommand,
    ) -> CouponSubscriptionRevokeFuture<'a>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use sdkwork_contract_service::CommerceServiceErrorKind;

    fn command() -> RevokeCouponSubscriptionCommand {
        RevokeCouponSubscriptionCommand {
            subject: AppMembershipSubject {
                tenant_id: 910001,
                organization_id: 910002,
                user_id: 910003,
            },
            order_id: "order-coupon".to_owned(),
            request_no: "request-coupon".to_owned(),
            idempotency_key: "membership-coupon-revoke:order-coupon".to_owned(),
            reason: "coupon order refunded".to_owned(),
        }
    }

    fn revocable_state() -> CouponSubscriptionRevocationState {
        CouponSubscriptionRevocationState {
            subscription_status: "active".to_owned(),
            subscription_source_order_id: "order-coupon".to_owned(),
            coupon_granted: true,
            grant_count: 2,
            cancelled_grant_count: 0,
            consumed_grant_count: 0,
            paid_refund_compensated: false,
        }
    }

    #[test]
    fn fingerprint_is_stable_across_identity_whitespace() {
        let mut replay = command();
        replay.order_id = " order-coupon ".to_owned();
        replay.request_no = " request-coupon ".to_owned();
        replay.idempotency_key = " membership-coupon-revoke:order-coupon ".to_owned();
        replay.reason = " coupon order refunded ".to_owned();
        assert_eq!(
            command().fingerprint().unwrap(),
            replay.fingerprint().unwrap()
        );
    }

    #[test]
    fn fingerprint_changes_with_every_ownership_or_request_fact() {
        let baseline = command().fingerprint().unwrap();
        for mutate in [
            |value: &mut RevokeCouponSubscriptionCommand| value.subject.tenant_id += 1,
            |value: &mut RevokeCouponSubscriptionCommand| value.subject.organization_id += 1,
            |value: &mut RevokeCouponSubscriptionCommand| value.subject.user_id += 1,
            |value: &mut RevokeCouponSubscriptionCommand| value.order_id = "order-2".to_owned(),
            |value: &mut RevokeCouponSubscriptionCommand| value.request_no = "request-2".to_owned(),
            |value: &mut RevokeCouponSubscriptionCommand| {
                value.idempotency_key = "membership-coupon-revoke:order-2".to_owned()
            },
            |value: &mut RevokeCouponSubscriptionCommand| value.reason = "other".to_owned(),
        ] {
            let mut changed = command();
            mutate(&mut changed);
            assert_ne!(baseline, changed.fingerprint().unwrap());
        }
    }

    #[test]
    fn revocable_coupon_subscription_passes_the_matrix() {
        assert!(
            evaluate_coupon_subscription_revocation("order-coupon", &revocable_state()).is_ok()
        );
    }

    #[test]
    fn every_non_revocable_state_fails_closed_with_conflict() {
        let matrix = [
            (
                "paid purchase refund already compensated",
                CouponSubscriptionRevocationState {
                    paid_refund_compensated: true,
                    ..revocable_state()
                },
            ),
            (
                "later order superseded the subscription",
                CouponSubscriptionRevocationState {
                    subscription_source_order_id: "order-later".to_owned(),
                    ..revocable_state()
                },
            ),
            (
                "subscription already cancelled without a revocation record",
                CouponSubscriptionRevocationState {
                    subscription_status: "cancelled".to_owned(),
                    ..revocable_state()
                },
            ),
            (
                "subscription is not coupon-granted",
                CouponSubscriptionRevocationState {
                    coupon_granted: false,
                    ..revocable_state()
                },
            ),
            (
                "coupon subscription created no grants",
                CouponSubscriptionRevocationState {
                    grant_count: 0,
                    ..revocable_state()
                },
            ),
            (
                "grant already revoked",
                CouponSubscriptionRevocationState {
                    cancelled_grant_count: 1,
                    ..revocable_state()
                },
            ),
            (
                "entitlement already consumed",
                CouponSubscriptionRevocationState {
                    consumed_grant_count: 1,
                    ..revocable_state()
                },
            ),
        ];
        for (name, state) in matrix {
            let error =
                evaluate_coupon_subscription_revocation("order-coupon", &state).expect_err(name);
            assert_eq!(error.kind(), &CommerceServiceErrorKind::Conflict, "{name}");
        }
    }

    #[test]
    fn expired_but_unconsumed_coupon_subscription_is_still_revocable() {
        let state = CouponSubscriptionRevocationState {
            subscription_status: "expired".to_owned(),
            ..revocable_state()
        };
        assert!(evaluate_coupon_subscription_revocation("order-coupon", &state).is_ok());
    }
}
