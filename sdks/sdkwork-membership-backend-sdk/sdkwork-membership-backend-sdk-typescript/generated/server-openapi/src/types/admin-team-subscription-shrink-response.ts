import type { AdminTeamSubscriptionShrinkOutcome } from './admin-team-subscription-shrink-outcome';

export interface AdminTeamSubscriptionShrinkResponse {
  code: 0;
  data: unknown & { item: AdminTeamSubscriptionShrinkOutcome; };
  /** Server-owned request correlation id. */
  traceId: string;
}
