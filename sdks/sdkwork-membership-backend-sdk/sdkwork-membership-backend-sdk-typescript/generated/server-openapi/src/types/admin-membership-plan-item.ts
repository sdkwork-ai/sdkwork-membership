import type { MembershipAudience } from './membership-audience';
import type { MembershipBenefitItem } from './membership-benefit-item';
import type { MembershipCategory } from './membership-category';

export interface AdminMembershipPlanItem {
  id: string;
  code: string;
  name: string;
  rank: string;
  benefits: MembershipBenefitItem[];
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
}
