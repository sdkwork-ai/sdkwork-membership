import type { AdminMembershipQualificationItem } from './admin-membership-qualification-item';
import type { MembershipAudience } from './membership-audience';
import type { MembershipBenefitItem } from './membership-benefit-item';
import type { MembershipCategory } from './membership-category';

export interface AdminMembershipPlanMutation {
  code: string;
  name: string;
  rank: string;
  benefits?: MembershipBenefitItem[] | null;
  status: 'active' | 'inactive' | 'disabled';
  category: MembershipCategory;
  audience: MembershipAudience;
  /** Full replacement set of plan qualifications. Omit to keep the current set; send an empty array to clear it. */
  qualifications?: AdminMembershipQualificationItem[] | null;
  /** Gifted platform AI quota; non-negative, `0` means no gift. */
  giftQuota?: string;
  /** Storefront visibility for the plan. Omitted on update preserves the current value; new plans default to true. Independent of lifecycle status, package availability, and existing entitlements. */
  visibleOnStorefront?: boolean;
}
