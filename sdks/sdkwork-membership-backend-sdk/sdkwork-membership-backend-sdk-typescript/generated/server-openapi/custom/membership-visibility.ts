import type { AdminMembershipPlanItem, AdminMembershipPlanMutation } from '../src/types/index.ts';

/** Storefront visibility is part of the membership-owned contract; no local wire DTO or custom transport. */
declare module '../src/types/admin-membership-plan-item' {
  interface AdminMembershipPlanItem { visibleOnStorefront: boolean }
}
declare module '../src/types/admin-membership-plan-mutation' {
  interface AdminMembershipPlanMutation { visibleOnStorefront?: boolean }
}
declare module '../src/api/memberships' {
  interface MembershipsPlansListParams { visibleOnStorefront?: boolean }
}
/** Keep the SDK's generated transport and unwrap semantics intact. */
export type MembershipVisibilityPlan = AdminMembershipPlanItem;
export type MembershipVisibilityMutation = AdminMembershipPlanMutation;
