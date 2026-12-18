import type { AdminTeamSubscriptionShrinkFuturePeriod } from './admin-team-subscription-shrink-future-period';

export interface AdminTeamSubscriptionShrinkRequest {
  subscriptionId: string;
  /** Current membership subscription version used for optimistic concurrency. */
  expectedVersion: string;
  /** New licensed seat total; must be between the occupied/term floor and the current seats. */
  targetSeats: string;
  /** Stable command idempotency key scoped to the caller organization. */
  idempotencyKey: string;
  /** Target organization for a tenant-scoped operator; organization-scoped callers may omit it. */
  organizationId?: string | null;
  /** Order-owned frozen shrink request reference authorizing the planned future period handling; required when futurePeriods is non-empty. */
  handlingRef?: string | null;
  /** Every paid future period the caller has frozen refund evidence for. Membership validates the exact contiguous period/source-order/target set and records it in the same immutable shrink receipt. */
  futurePeriods?: AdminTeamSubscriptionShrinkFuturePeriod[];
}
