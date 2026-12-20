//! Typed account-owned enterprise service availability for membership.
//!
//! Membership does not read `acct_*` tables and does not recompute Credits.
//! New seat occupancy consults this port before allocating, so an organization
//! whose account domain reports no usable Token Bank Credits (and no explicit
//! BYOK policy) cannot grow its occupied seat count.
//!
//! An unwired port keeps the pre-gate membership behavior for legacy/tests.
//! Production composition wires [`AccountEnterpriseServiceAvailability`] over
//! the account repository's availability read.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use sdkwork_account_service::{
    TeamServiceAvailability as AccountTeamServiceAvailability,
    TeamServiceAvailabilityPort as AccountTeamServiceAvailabilityPort,
    TeamServiceAvailabilityQuery as AccountTeamServiceAvailabilityQuery,
};
use sdkwork_contract_service::CommerceServiceError;

/// Verified tenant/organization pair whose seat pool is being changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnterpriseServiceAvailabilityQuery {
    pub tenant_id: String,
    pub organization_id: String,
}

/// Decision returned by the enterprise service availability port.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnterpriseServiceAvailability {
    /// Positive usable (unexpired, unreserved) Token Bank Credits exist.
    CreditsAvailable,
    /// The server-owned account billing policy explicitly classifies the
    /// organization as BYOK; no Credits are required.
    ByokExempt,
    /// New seat occupancy must be refused. `reason` is a stable,
    /// non-sensitive reason code suitable for the conflict message.
    Unavailable { reason: String },
}

impl EnterpriseServiceAvailability {
    pub fn is_available(&self) -> bool {
        matches!(self, Self::CreditsAvailable | Self::ByokExempt)
    }
}

pub type EnterpriseServiceAvailabilityFuture<'a> = Pin<
    Box<
        dyn Future<Output = Result<EnterpriseServiceAvailability, CommerceServiceError>>
            + Send
            + 'a,
    >,
>;

pub trait EnterpriseServiceAvailabilityPort: Send + Sync + std::fmt::Debug {
    fn check_team_service_availability<'a>(
        &'a self,
        query: EnterpriseServiceAvailabilityQuery,
    ) -> EnterpriseServiceAvailabilityFuture<'a>;
}

/// Adapter over the account-service-owned availability read.
#[derive(Debug)]
pub struct AccountEnterpriseServiceAvailability {
    account: Arc<dyn AccountTeamServiceAvailabilityPort>,
}

impl AccountEnterpriseServiceAvailability {
    pub fn new(account: Arc<dyn AccountTeamServiceAvailabilityPort>) -> Self {
        Self { account }
    }
}

impl EnterpriseServiceAvailabilityPort for AccountEnterpriseServiceAvailability {
    fn check_team_service_availability<'a>(
        &'a self,
        query: EnterpriseServiceAvailabilityQuery,
    ) -> EnterpriseServiceAvailabilityFuture<'a> {
        Box::pin(async move {
            // Membership persists the service-resolved organization subject as
            // text (`iamorg-<uuid>` or a snowflake id). The account domain keys
            // every organization-scoped row by the positive numeric scope the
            // canonical projection assigns to that subject; passing the raw
            // string makes the account availability read fail validation and
            // turns every seat allocation into a fake "unavailable" outcome.
            let Some(organization_scope_id) =
                sdkwork_utils_rust::organization_scope_id(Some(query.organization_id.as_str()))
            else {
                return Ok(EnterpriseServiceAvailability::Unavailable {
                    reason: "account_service_availability_unavailable".to_owned(),
                });
            };
            match self
                .account
                .team_service_availability(AccountTeamServiceAvailabilityQuery {
                    tenant_id: query.tenant_id,
                    organization_id: organization_scope_id.to_string(),
                })
                .await
            {
                Ok(AccountTeamServiceAvailability::ByokExempt) => {
                    Ok(EnterpriseServiceAvailability::ByokExempt)
                }
                Ok(AccountTeamServiceAvailability::CreditsAvailable { usable_points })
                    if usable_points > 0 =>
                {
                    Ok(EnterpriseServiceAvailability::CreditsAvailable)
                }
                Ok(AccountTeamServiceAvailability::CreditsAvailable { .. })
                | Ok(AccountTeamServiceAvailability::NoUsableCredits) => {
                    Ok(EnterpriseServiceAvailability::Unavailable {
                        reason: "no_usable_token_bank_credits".to_owned(),
                    })
                }
                Err(_) => Ok(EnterpriseServiceAvailability::Unavailable {
                    reason: "account_service_availability_unavailable".to_owned(),
                }),
            }
        })
    }
}

/// Resolve the account availability decision once per membership write.
///
/// A missing port is the explicit legacy/test default: membership behaves as
/// it did before the gate existed. Production composition wires the account
/// adapter, so the default never weakens a production seat write.
pub(crate) async fn resolve_enterprise_service_availability(
    port: Option<&dyn EnterpriseServiceAvailabilityPort>,
    tenant_id: &str,
    organization_id: &str,
) -> EnterpriseServiceAvailability {
    let Some(port) = port else {
        return EnterpriseServiceAvailability::CreditsAvailable;
    };
    match port
        .check_team_service_availability(EnterpriseServiceAvailabilityQuery {
            tenant_id: tenant_id.to_owned(),
            organization_id: organization_id.to_owned(),
        })
        .await
    {
        Ok(decision) => decision,
        Err(_) => EnterpriseServiceAvailability::Unavailable {
            reason: "account_service_availability_unavailable".to_owned(),
        },
    }
}

/// Refuse a new occupancy with a typed conflict and stable reason prefix.
pub(crate) fn ensure_enterprise_service_available(
    availability: &EnterpriseServiceAvailability,
) -> Result<(), CommerceServiceError> {
    if availability.is_available() {
        Ok(())
    } else {
        match availability {
            EnterpriseServiceAvailability::Unavailable { reason } => {
                Err(CommerceServiceError::conflict(format!(
                    "enterprise_service_unavailable: {reason}"
                )))
            }
            _ => Ok(()),
        }
    }
}

/// Project the membership decision into the non-sensitive overview read state.
///
/// `unknown` is used when the account availability read itself could not be
/// completed; the stable reason is preserved for the console to display.
pub(crate) fn service_availability_state(
    availability: &EnterpriseServiceAvailability,
) -> (&'static str, Option<&str>) {
    match availability {
        EnterpriseServiceAvailability::CreditsAvailable => ("available", None),
        EnterpriseServiceAvailability::ByokExempt => ("byok", None),
        EnterpriseServiceAvailability::Unavailable { reason }
            if reason == "account_service_availability_unavailable" =>
        {
            ("unknown", Some(reason.as_str()))
        }
        EnterpriseServiceAvailability::Unavailable { reason } => {
            ("unavailable", Some(reason.as_str()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug)]
    struct FixedAccount {
        result: Option<AccountTeamServiceAvailability>,
    }

    impl AccountTeamServiceAvailabilityPort for FixedAccount {
        fn team_service_availability<'a>(
            &'a self,
            _query: AccountTeamServiceAvailabilityQuery,
        ) -> sdkwork_account_service::TeamServiceAvailabilityFuture<'a> {
            let result = self.result.clone();
            Box::pin(async move {
                match result {
                    Some(outcome) => Ok(outcome),
                    None => Err(CommerceServiceError::storage(
                        "account availability read failed",
                    )),
                }
            })
        }
    }

    async fn decision(result: Option<AccountTeamServiceAvailability>) -> EnterpriseServiceAvailability {
        let adapter = AccountEnterpriseServiceAvailability::new(Arc::new(FixedAccount { result }));
        adapter
            .check_team_service_availability(EnterpriseServiceAvailabilityQuery {
                tenant_id: "100".to_owned(),
                organization_id: "200".to_owned(),
            })
            .await
            .expect("the adapter maps account errors into an unavailable decision")
    }

    #[tokio::test]
    async fn adapter_requires_positive_credits_or_explicit_byok() {
        assert_eq!(
            decision(Some(AccountTeamServiceAvailability::CreditsAvailable {
                usable_points: 1,
            }))
            .await,
            EnterpriseServiceAvailability::CreditsAvailable
        );
        assert_eq!(
            decision(Some(AccountTeamServiceAvailability::ByokExempt)).await,
            EnterpriseServiceAvailability::ByokExempt
        );
        for result in [
            Some(AccountTeamServiceAvailability::CreditsAvailable { usable_points: 0 }),
            Some(AccountTeamServiceAvailability::NoUsableCredits),
            None,
        ] {
            let mapped = decision(result).await;
            assert!(!mapped.is_available());
            let error = ensure_enterprise_service_available(&mapped)
                .expect_err("unavailable must refuse new occupancy");
            assert!(error.message().starts_with("enterprise_service_unavailable:"));
        }
    }

    #[derive(Debug)]
    struct RecordingAccount {
        recorded_organization_id: std::sync::Mutex<Option<String>>,
    }

    impl AccountTeamServiceAvailabilityPort for RecordingAccount {
        fn team_service_availability<'a>(
            &'a self,
            query: AccountTeamServiceAvailabilityQuery,
        ) -> sdkwork_account_service::TeamServiceAvailabilityFuture<'a> {
            *self.recorded_organization_id.lock().expect("lock") =
                Some(query.organization_id);
            Box::pin(async move {
                Ok(AccountTeamServiceAvailability::CreditsAvailable {
                    usable_points: 1,
                })
            })
        }
    }

    #[tokio::test]
    async fn adapter_projects_the_text_plane_organization_id_to_its_numeric_scope() {
        let organization_id = "iamorg-500e6f87-aca2-4731-b4e3-087f9ecb0249";
        let account = Arc::new(RecordingAccount {
            recorded_organization_id: std::sync::Mutex::new(None),
        });
        let adapter = AccountEnterpriseServiceAvailability::new(account.clone());

        let available = adapter
            .check_team_service_availability(EnterpriseServiceAvailabilityQuery {
                tenant_id: "100001".to_owned(),
                organization_id: organization_id.to_owned(),
            })
            .await
            .expect("the adapter must accept the membership organization subject");

        assert!(available.is_available(), "a funded numeric scope is available");
        assert_eq!(
            account.recorded_organization_id.lock().expect("lock").as_deref(),
            Some("2904049576270590581"),
            "account receives the canonical numeric scope, never the raw iamorg- id"
        );
    }

    #[tokio::test]
    async fn adapter_keeps_numeric_organization_ids_unchanged() {
        let account = Arc::new(RecordingAccount {
            recorded_organization_id: std::sync::Mutex::new(None),
        });
        let adapter = AccountEnterpriseServiceAvailability::new(account.clone());

        adapter
            .check_team_service_availability(EnterpriseServiceAvailabilityQuery {
                tenant_id: "100001".to_owned(),
                organization_id: "200001".to_owned(),
            })
            .await
            .expect("numeric organization scope");

        assert_eq!(
            account.recorded_organization_id.lock().expect("lock").as_deref(),
            Some("200001")
        );
    }

    #[test]
    fn overview_state_is_typed_and_preserves_unavailable_reason() {
        assert_eq!(
            service_availability_state(&EnterpriseServiceAvailability::CreditsAvailable),
            ("available", None)
        );
        assert_eq!(
            service_availability_state(&EnterpriseServiceAvailability::ByokExempt),
            ("byok", None)
        );
        assert_eq!(
            service_availability_state(&EnterpriseServiceAvailability::Unavailable {
                reason: "no_usable_token_bank_credits".to_owned(),
            }),
            ("unavailable", Some("no_usable_token_bank_credits"))
        );
        assert_eq!(
            service_availability_state(&EnterpriseServiceAvailability::Unavailable {
                reason: "account_service_availability_unavailable".to_owned(),
            }),
            ("unknown", Some("account_service_availability_unavailable"))
        );
    }
}
