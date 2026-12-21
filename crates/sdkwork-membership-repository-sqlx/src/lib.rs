pub mod catalog;
mod coupon_subscription_revoke;
mod coupon_subscription_revoke_types;
mod entity_id;
mod enterprise_service_availability;
pub mod pagination;
mod postgres;
mod purchase_refund;
mod purchase_refund_types;
mod read_model;
pub mod shared;
mod team_credit;
mod team_seat_claims;
mod team_shrink;
pub mod team_term;
mod types;

pub use coupon_subscription_revoke_types::{
    CouponSubscriptionRevokeFuture, MembershipCouponSubscriptionRevokePort,
    RevokeCouponSubscriptionCommand, RevokeCouponSubscriptionOutcome,
};
pub use entity_id::SnowflakeMembershipEntityIdGenerator;
pub use enterprise_service_availability::{
    AccountEnterpriseServiceAvailability, EnterpriseServiceAvailability,
    EnterpriseServiceAvailabilityFuture, EnterpriseServiceAvailabilityPort,
    EnterpriseServiceAvailabilityQuery,
};
pub use postgres::PostgresCommerceMembershipStore;
pub use postgres::resolve_team_organization_subject_by_scope;
pub use purchase_refund_types::{
    CompensateMembershipPurchaseCommand, CompensateMembershipPurchaseOutcome,
    MembershipPurchaseRefundFuture, MembershipPurchaseRefundPort,
};
/// IAM-owned in-process organization directory port, re-exported so test
/// doubles can replace the sqlx implementation through
/// [`PostgresCommerceMembershipStore::with_organization_directory`].
///
/// Membership consumes this port instead of reading IAM tables
/// (`MODULE_SPEC.md` §4.2.1, `DOMAIN_SPEC.md` §5).
pub use sdkwork_iam_directory_repository_sqlx::{
    IamDepartmentMemberRecord, IamDirectoryError, IamDirectoryFuture,
    IamOrganizationDepartmentRecord, IamOrganizationDirectory, IamOrganizationMemberQuery,
    IamOrganizationMemberRecord, IamOrganizationRecord, SqlxIamOrganizationDirectory,
};
pub use team_credit::{
    ensure_due_team_credit_cycles, process_due_team_credit_postings, TeamCreditProcessOutcome,
    MEMBERSHIP_TEAM_CREDIT_SOURCE_TYPE,
};
pub use team_seat_claims::{SystemTeamSeatReconcileFailure, SystemTeamSeatReconcileOutcome};
pub use team_shrink::{
    TeamSubscriptionShrinkCommand, TeamSubscriptionShrinkFuturePeriod,
    TeamSubscriptionShrinkOutcome,
};
pub use team_term::{
    load_current_team_term, parse_team_term_timestamp, CurrentMembershipTeamTerm,
    MembershipSeatExpansionQuote, MembershipTeamTerm, MembershipTeamTermCapture,
};
pub use types::{
    admin_membership_catalog_meta, default_billing_cycle_for_duration,
    is_subscription_billing_cycle, is_valid_membership_audience, is_valid_membership_billing_cycle,
    is_valid_membership_category, is_valid_membership_purchase_model,
    is_valid_membership_qualification_type, is_valid_membership_seat_policy,
    is_valid_membership_seat_policy_update, plan_audience_change_conflicts,
    validate_membership_seat_policy_update, AddTeamSeatBlacklistCommand,
    AdminAddTeamSeatBlacklistCommand, AdminAllocateTeamSeatsCommand, AdminAssignTeamSeatCommand,
    AdminBulkReleaseTeamSeatsCommand, AdminTeamSeatAssignmentHistoryEntry,
    AdminTeamSeatBulkReleaseResult, AdminTeamSeatDetail, AdminTeamSeatDetailQuery,
    AdminCreateTeamSeatPolicyCommand, AdminDeleteTeamSeatPolicyCommand, AdminExportTeamSeatsQuery,
    AdminExpandTeamSubscriptionSeatsCommand, AdminGrantTeamSubscriptionCommand,
    AdminMembershipCatalogMeta, AdminMembershipEntitlementItem,
    AdminMembershipFuture, AdminMembershipMemberItem, AdminMembershipPackageGroupItem,
    AdminMembershipPackageGroupMutation, AdminMembershipPackageItem,
    AdminMembershipPackageMutation, AdminMembershipPlanItem, AdminMembershipPlanMutation,
    AdminMembershipProgramContactMutation, AdminMembershipProgramItem, AdminMembershipProgramTier,
    AdminMembershipProgramTierMutation, AdminMembershipQualificationItem, AdminMembershipStore,
    AdminMembershipSubject, AdminReconcileTeamSeatsCommand, AdminReleaseTeamSeatCommand,
    AdminRemoveTeamSeatBlacklistCommand, AdminTeamSeatBlacklistEntry, AdminTeamSeatBlacklistResult,
    AdminTeamSeatExportResult, AdminTeamSeatItem, AdminTeamSeatOverview,
    AdminTeamSeatOverviewQuery, AdminTeamSeatPolicy, AdminTeamSeatPolicyDeleteResult,
    AdminTeamSeatReconciliation, AdminTeamSeatUnmetCandidate, AdminTeamSubscriptionItem,
    AdminTriggerTeamSeatLoginCommand, AdminUpdateTeamSeatPolicyAllocationCommand,
    AdminUpdateTeamSeatPolicyCommand, AllocateTeamSeatsCommand, AppMembershipBenefitItem,
    AppMembershipCommandFuture, AppMembershipDailyRewardResponse,
    AppMembershipDailyRewardStatusResponse, AppMembershipEntityIdGenerator,
    AppMembershipFulfillmentFuture, AppMembershipInfoResponse, AppMembershipListQuery,
    AppMembershipPackageGroupItem, AppMembershipPackageItem, AppMembershipPlanItem,
    AppMembershipPointsBalanceResponse, AppMembershipPointsHistoryItem,
    AppMembershipPointsHistoryQuery, AppMembershipPrivilegeUsageResponse, AppMembershipProgramItem,
    AppMembershipProgramTier, AppMembershipPurchaseOutcome, AppMembershipReadFuture,
    AppMembershipResult, AppMembershipStatusResponse, AppMembershipStore, AppMembershipSubject,
    AppMembershipTeamScope, AssignTeamSeatCommand, BindTeamSubscriptionCommand,
    ConsumeSubscriptionQuotaCommand, CouponSubscriptionFulfillmentFuture,
    CouponSubscriptionFulfillmentOutcome, CreateAdminMembershipPackageCommand,
    CreateAdminMembershipPackageGroupCommand, CreateAdminMembershipPlanCommand,
    CreateTeamSeatPolicyCommand, DeleteAdminMembershipPackageCommand,
    DeleteAdminMembershipPackageGroupCommand, DeleteAdminMembershipPlanCommand,
    DeleteTeamSeatPolicyCommand, ExportTeamSeatsQuery, FeatureAccessCheckOutcome,
    FeatureAccessCheckQuery, FulfillMembershipPurchaseCommand, FulfillMembershipPurchaseOutcome,
    FulfillPaidMembershipPurchaseCommand, GrantCouponSubscriptionCommand,
    ListAdminMembershipEntitlementsQuery, ListAdminMembershipMembersQuery,
    ListAdminMembershipPackageGroupsQuery, ListAdminMembershipPackagesQuery,
    ListAdminMembershipPlansQuery, ListAdminTeamSeatAuditQuery, ListAdminTeamSeatBlacklistQuery,
    ListAdminTeamSeatPoliciesQuery, ListAdminTeamSeatUnmetQuery, ListAdminTeamSeatsQuery,
    ListAdminTeamSubscriptionsQuery, ListTeamSeatAuditQuery, ListTeamSeatBlacklistQuery,
    ListTeamSeatPoliciesQuery, ListTeamSeatUnmetQuery,
    MembershipLifecycleSweepOutcome, MembershipProgramContact, MembershipTermDuration,
    RechargeSubscriptionQuotaCommand, ReconcileTeamSeatsCommand, RemoveTeamSeatBlacklistCommand,
    RetrieveAdminMembershipMemberQuery, RevokeTeamSeatCommand, SubmitMembershipPurchaseCommand,
    SubscriptionQuotaConsumptionFuture, SubscriptionQuotaConsumptionOutcome,
    SubscriptionQuotaRechargeFuture, SubscriptionQuotaRechargeOutcome, SystemTeamSeatLoginCommand,
    BulkReleaseTeamSeatsCommand, TeamSeatAssignment, TeamSeatAssignmentHistoryEntry,
    TeamSeatAuditEntry, TeamSeatBlacklistEntry, TeamSeatBlacklistResult, TeamSeatBulkReleaseItem,
    TeamSeatBulkReleaseResult, TeamSeatChangeLogEntry, TeamSeatDetail, TeamSeatDetailQuery,
    TeamSeatExportResult,
    TeamSeatOverview, TeamSeatPolicy, TeamSeatPolicyDeleteResult, TeamSeatReconciliation,
    TeamSeatSourceClaimHistory, TeamSeatUnmetCandidate, TeamSeatsQuery, TeamSubscriptionOverview,
    TeamSubscriptionQuery,
    TriggerTeamSeatLoginCommand, UpdateAdminMembershipMemberStatusCommand,
    UpdateAdminMembershipPackageCommand, UpdateAdminMembershipPackageGroupCommand,
    UpdateAdminMembershipPlanCommand, UpdateAdminMembershipProgramCommand,
    UpdateTeamSeatPolicyAllocationCommand, UpdateTeamSeatPolicyCommand, MEMBERSHIP_AUDIENCES,
    MEMBERSHIP_BILLING_CYCLES, MEMBERSHIP_CATEGORIES, MEMBERSHIP_PURCHASE_ACTION_ADD_SEATS,
    MEMBERSHIP_QUALIFICATION_TYPES, MEMBERSHIP_SEAT_ALLOCATION_TYPES,
    MEMBERSHIP_SEAT_ASSIGNMENT_STATES, MEMBERSHIP_SEAT_BLACKLIST_STATES,
    MEMBERSHIP_SEAT_CLAIM_STATES, MEMBERSHIP_SEAT_POLICIES, MEMBERSHIP_SEAT_POLICY_STATES,
    MEMBERSHIP_SEAT_POLICY_UPDATES, MEMBERSHIP_SEAT_SOURCE_TYPES, MEMBERSHIP_SEAT_UNMET_REASONS,
    MEMBERSHIP_SUBSCRIPTION_BILLING_CYCLES,
};
