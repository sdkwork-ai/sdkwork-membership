import type { AdminMembershipQualificationItem } from './admin-membership-qualification-item';
import type { MembershipAudience } from './membership-audience';
import type { MembershipBenefitItem } from './membership-benefit-item';
import type { MembershipCategory } from './membership-category';

export interface AdminMembershipPlanItem {
  id: string;
  code: string;
  name: string;
  rank: string;
  benefits: MembershipBenefitItem[];
  /** Qualifications this plan grants to the buying subject (for example the angel-investor qualification or enterprise organization capabilities). */
  qualifications: AdminMembershipQualificationItem[];
  /** Platform AI quota gifted with a purchase. `0` means no gift, which is the default for angel plans: buying the plan only buys the investor qualification. */
  giftQuota: string;
  status: 'active' | 'inactive' | 'disabled';
  createdAt?: string;
  updatedAt?: string;
  category: MembershipCategory;
  audience: MembershipAudience;
  /** Plan description; auto-provisioned placeholders carry an Auto-provisioned marker. */
  description?: string | null;
  /** Number of non-disabled packages that sell this plan. */
  packageCount: string;
  /** Distinct billing cycles (`once` | `day` | `week` | `month` | `quarter` | `year`) of the package groups that sell this plan, in canonical order. */
  billingCycles: string[];
  /** Whether this plan may appear in the storefront. Does not grant, revoke, or restore entitlements, or alter selling status. */
  visibleOnStorefront?: boolean;
}
