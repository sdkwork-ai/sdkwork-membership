pub mod catalog;
pub(crate) mod catalog_visibility;
mod coupon_subscription_revoke;
mod coupon_subscription_revoke_types;
mod entity_id;
pub mod pagination;
mod postgres;
mod purchase_refund;
mod purchase_refund_types;
mod read_model;
pub mod shared;
mod types;

pub use coupon_subscription_revoke_types::{
    CouponSubscriptionRevokeFuture, MembershipCouponSubscriptionRevokePort,
    RevokeCouponSubscriptionCommand, RevokeCouponSubscriptionOutcome,
};
pub use entity_id::SnowflakeMembershipEntityIdGenerator;
pub use postgres::PostgresCommerceMembershipStore;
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
    IamDirectoryError, IamDirectoryFuture, IamOrganizationDirectory, IamOrganizationMemberQuery,
    IamOrganizationMemberRecord, IamOrganizationRecord, SqlxIamOrganizationDirectory,
};
pub use types::{
    admin_membership_catalog_meta, default_billing_cycle_for_duration,
    is_subscription_billing_cycle, is_valid_membership_audience, is_valid_membership_billing_cycle,
    is_valid_membership_category, is_valid_membership_purchase_model,
    is_valid_membership_qualification_type, is_valid_membership_seat_policy,
    plan_audience_change_conflicts, AdminAllocateTeamSeatsCommand, AdminAssignTeamSeatCommand,
    AdminGrantTeamSubscriptionCommand, AdminMembershipCatalogMeta, AdminMembershipEntitlementItem,
    AdminMembershipFuture, AdminMembershipMemberItem, AdminMembershipPackageGroupItem,
    AdminMembershipPackageGroupMutation, AdminMembershipPackageItem,
    AdminMembershipPackageMutation, AdminMembershipPlanItem, AdminMembershipPlanMutation,
    AdminMembershipProgramContactMutation, AdminMembershipProgramItem, AdminMembershipProgramTier,
    AdminMembershipProgramTierMutation, AdminMembershipQualificationItem, AdminMembershipStore,
    AdminMembershipSubject, AdminReconcileTeamSeatsCommand, AdminReleaseTeamSeatCommand,
    AdminTeamSeatItem, AdminTeamSeatReconciliation, AdminTeamSubscriptionItem,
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
    DeleteAdminMembershipPackageCommand, DeleteAdminMembershipPackageGroupCommand,
    DeleteAdminMembershipPlanCommand, FeatureAccessCheckOutcome, FeatureAccessCheckQuery,
    FulfillMembershipPurchaseCommand, FulfillMembershipPurchaseOutcome,
    FulfillPaidMembershipPurchaseCommand, GrantCouponSubscriptionCommand,
    ListAdminMembershipEntitlementsQuery, ListAdminMembershipMembersQuery,
    ListAdminMembershipPackageGroupsQuery, ListAdminMembershipPackagesQuery,
    ListAdminMembershipPlansQuery, ListAdminTeamSeatsQuery, ListAdminTeamSubscriptionsQuery,
    MembershipLifecycleSweepOutcome, MembershipProgramContact, MembershipTermDuration,
    RechargeSubscriptionQuotaCommand, ReconcileTeamSeatsCommand,
    RetrieveAdminMembershipMemberQuery, RevokeTeamSeatCommand, SubmitMembershipPurchaseCommand,
    SubscriptionQuotaConsumptionFuture, SubscriptionQuotaConsumptionOutcome,
    SubscriptionQuotaRechargeFuture, SubscriptionQuotaRechargeOutcome, TeamSeatAssignment,
    TeamSeatReconciliation, TeamSeatsQuery, TeamSubscriptionOverview, TeamSubscriptionQuery,
    UpdateAdminMembershipMemberStatusCommand, UpdateAdminMembershipPackageCommand,
    UpdateAdminMembershipPackageGroupCommand, UpdateAdminMembershipPlanCommand,
    UpdateAdminMembershipProgramCommand, UpdateTeamSeatPolicyCommand, MEMBERSHIP_AUDIENCES,
    MEMBERSHIP_BILLING_CYCLES, MEMBERSHIP_CATEGORIES, MEMBERSHIP_PURCHASE_ACTION_ADD_SEATS,
    MEMBERSHIP_QUALIFICATION_TYPES, MEMBERSHIP_SEAT_ASSIGNMENT_STATES, MEMBERSHIP_SEAT_POLICIES,
    MEMBERSHIP_SUBSCRIPTION_BILLING_CYCLES,
};
