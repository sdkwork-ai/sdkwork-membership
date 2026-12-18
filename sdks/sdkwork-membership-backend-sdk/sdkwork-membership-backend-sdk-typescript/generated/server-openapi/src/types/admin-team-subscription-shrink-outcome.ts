import type { AdminTeamSubscriptionShrinkFuturePeriod } from './admin-team-subscription-shrink-future-period';

export interface AdminTeamSubscriptionShrinkOutcome {
  subscriptionId: string;
  /** Licensed seats before this shrink. */
  previousSeats: string;
  /** Allocated seats counted from active and suspended assignments. */
  occupiedSeats: string;
  /** Maximum of the immutable term seat minimum and occupied seats. */
  floorSeats: string;
  /** Licensed seats after this shrink. */
  targetSeats: string;
  /** Subscription version after the shrink. */
  version: string;
  acceptedAt: string;
  replayed: boolean;
  /** True when the requested target equals the current licensed capacity; no version change or cap posting is made. */
  noOp: boolean;
  /** Durable pending credit-cap obligation, when a configured rate created one. */
  creditCapPostingId: string | null;
  /** Membership-owned immutable shrink receipt id; null for an equal-target no-op. */
  shrinkId: string | null;
  /** Echo of the authorized order handling reference, when future paid periods were handled. */
  handlingRef: string | null;
  /** Future paid periods updated and recorded in this receipt; empty for a single-period subscription or equal-target no-op. */
  futurePeriods: AdminTeamSubscriptionShrinkFuturePeriod[];
}
