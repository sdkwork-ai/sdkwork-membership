import type { MembershipAudience } from './membership-audience';
import type { MembershipCategory } from './membership-category';

export interface AdminMembershipPackageItem {
  id: string;
  code: string;
  packageGroupId: string;
  planId: string;
  name: string;
  priceAmount: string;
  currencyCode: string;
  durationDays: string;
  /** Discount rate percentage: 100 means no discount, 90 means pay 90 percent of the price. */
  discount: number;
  status: 'active' | 'inactive' | 'disabled';
  createdAt?: string;
  updatedAt?: string;
  category: MembershipCategory;
  audience: MembershipAudience;
  /** Purchase recurrence cycle. `once` is a one-time purchase (no renewal), `day`/`week` are prepaid passes, and `month`/`quarter`/`year` are recurring subscriptions. Omitting it on a mutation keeps the duration-derived default, which never implies `once`. */
  billingCycle: 'once' | 'day' | 'week' | 'month' | 'quarter' | 'year';
}
