import type { AdminTeamSubscriptionItem } from './admin-team-subscription-item';

export interface AdminTeamSubscriptionResponse {
  code: 0;
  data: unknown & { item: AdminTeamSubscriptionItem; };
  /** Server-owned request correlation id. */
  traceId: string;
}
