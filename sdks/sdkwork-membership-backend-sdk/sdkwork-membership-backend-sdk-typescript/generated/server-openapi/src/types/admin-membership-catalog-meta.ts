import type { MembershipAudience } from './membership-audience';
import type { MembershipCategory } from './membership-category';

export interface AdminMembershipCatalogMeta {
  categories: MembershipCategory[];
  audiences: MembershipAudience[];
  planStatuses: string[];
  packageStatuses: string[];
  packageGroupStatuses: string[];
  billingCycles: string[];
  benefitTypes: string[];
  qualificationTypes: string[];
  subscriptionStatuses: string[];
}
