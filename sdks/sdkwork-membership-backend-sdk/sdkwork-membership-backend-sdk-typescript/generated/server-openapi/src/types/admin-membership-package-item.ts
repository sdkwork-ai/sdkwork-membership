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
  /** Backend-assigned package external id; the value order creation and the operator grant resolve by. */
  externalId: string;
  /** Minimum purchasable seat quantity for per-seat team packages. */
  seatMin: string;
  /** Maximum purchasable seat quantity for per-seat team packages. */
  seatMax: string;
  /** Membership points every assigned seat receives per billing period. */
  seatPointsAmount: string;
  /** Optional monthly team Credits rate per seat. Null keeps legacy package-period points issuance. */
  seatMonthlyCreditQuantity?: string | null;
  /** Policy version paired with seatMonthlyCreditQuantity. */
  seatCreditPolicyVersion?: string | null;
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
