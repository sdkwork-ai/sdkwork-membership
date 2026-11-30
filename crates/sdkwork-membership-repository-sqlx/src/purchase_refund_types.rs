use std::future::Future;
use std::pin::Pin;

use sdkwork_contract_service::CommerceServiceError;
use serde::Serialize;

use crate::{AppMembershipResult, AppMembershipSubject};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompensateMembershipPurchaseCommand {
    pub subject: AppMembershipSubject,
    pub refund_id: String,
    pub refund_no: String,
    pub order_id: String,
    pub amount: i64,
    pub currency_code: String,
    pub request_no: String,
    pub idempotency_key: String,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CompensateMembershipPurchaseOutcome {
    pub accepted: bool,
    pub replayed: bool,
    pub fulfillment_status: String,
    pub compensation_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MembershipPurchaseFulfillmentSnapshot {
    pub tenant_id: i64,
    pub organization_id: i64,
    pub owner_user_id: i64,
    pub order_id: String,
    pub order_no: String,
    pub action: String,
    pub package_id: i64,
    pub seats: i64,
    pub paid_amount: i64,
    pub currency_code: String,
    pub subscription_id: Option<String>,
    pub period_id: Option<String>,
    pub grant_ids: Vec<String>,
    pub previous_subscription_json: Option<String>,
    pub request_no: String,
    pub idempotency_key: String,
    pub paid_at: String,
}

impl CompensateMembershipPurchaseCommand {
    pub(crate) fn fingerprint(&self) -> AppMembershipResult<String> {
        serde_json::to_string(&serde_json::json!({
            "tenantId": self.subject.tenant_id,
            "organizationId": self.subject.organization_id,
            "ownerUserId": self.subject.user_id,
            "refundId": self.refund_id.trim(),
            "refundNo": self.refund_no.trim(),
            "orderId": self.order_id.trim(),
            "amount": self.amount,
            "currencyCode": self.currency_code.trim().to_ascii_uppercase(),
            "requestNo": self.request_no.trim(),
            "idempotencyKey": self.idempotency_key.trim(),
        }))
        .map_err(|_| {
            CommerceServiceError::invalid_state("failed to serialize membership refund request")
        })
    }
}

pub type MembershipPurchaseRefundFuture<'a> = Pin<
    Box<dyn Future<Output = AppMembershipResult<CompensateMembershipPurchaseOutcome>> + Send + 'a>,
>;

pub trait MembershipPurchaseRefundPort: Send + Sync {
    fn compensate_paid_purchase<'a>(
        &'a self,
        command: CompensateMembershipPurchaseCommand,
    ) -> MembershipPurchaseRefundFuture<'a>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command() -> CompensateMembershipPurchaseCommand {
        CompensateMembershipPurchaseCommand {
            subject: AppMembershipSubject {
                tenant_id: 1,
                organization_id: 2,
                user_id: 3,
            },
            refund_id: "refund-1".to_owned(),
            refund_no: "RF-1".to_owned(),
            order_id: "order-1".to_owned(),
            amount: 6500,
            currency_code: "cny".to_owned(),
            request_no: "request-1".to_owned(),
            idempotency_key: "membership-refund:refund-1".to_owned(),
        }
    }

    #[test]
    fn refund_fingerprint_is_stable_across_currency_case_and_identity_whitespace() {
        let mut replay = command();
        replay.currency_code = " CNY ".to_owned();
        replay.refund_id = " refund-1 ".to_owned();
        assert_eq!(
            command().fingerprint().unwrap(),
            replay.fingerprint().unwrap()
        );
    }

    #[test]
    fn refund_fingerprint_changes_with_every_financial_or_ownership_fact() {
        let baseline = command().fingerprint().unwrap();
        for mutate in [
            |value: &mut CompensateMembershipPurchaseCommand| value.amount = 6499,
            |value: &mut CompensateMembershipPurchaseCommand| {
                value.currency_code = "USD".to_owned()
            },
            |value: &mut CompensateMembershipPurchaseCommand| value.subject.organization_id = 4,
            |value: &mut CompensateMembershipPurchaseCommand| value.subject.user_id = 4,
            |value: &mut CompensateMembershipPurchaseCommand| value.order_id = "order-2".to_owned(),
            |value: &mut CompensateMembershipPurchaseCommand| value.refund_no = "RF-2".to_owned(),
        ] {
            let mut changed = command();
            mutate(&mut changed);
            assert_ne!(baseline, changed.fingerprint().unwrap());
        }
    }
}
