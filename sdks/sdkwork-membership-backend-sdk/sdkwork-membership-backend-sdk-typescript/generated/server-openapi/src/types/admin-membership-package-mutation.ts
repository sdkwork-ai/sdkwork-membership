import type { MembershipCategory } from './membership-category';

export interface AdminMembershipPackageMutation {
  code: string;
  packageGroupId: string;
  planId: string;
  /** Purchase recurrence cycle. `once` is a one-time purchase (no renewal), `day`/`week` are prepaid passes, and `month`/`quarter`/`year` are recurring subscriptions. Omitting it on a mutation keeps the duration-derived default, which never implies `once`. */
  billingCycle?: 'once' | 'day' | 'week' | 'month' | 'quarter' | 'year';
  name: string;
  priceAmount: string;
  currencyCode: string;
  durationDays: string;
  /** Discount rate percentage: 100 means no discount, 90 means pay 90 percent of the price. */
  discount: number;
  status: 'active' | 'inactive' | 'disabled';
  category: MembershipCategory;
  /** Optional monthly team Credits per seat. Supply together with seatCreditPolicyVersion; omitting both preserves an existing setting. */
  seatMonthlyCreditQuantity?: string;
  /** Version of the team monthly Credits policy. Supply together with seatMonthlyCreditQuantity. */
  seatCreditPolicyVersion?: string;
}
