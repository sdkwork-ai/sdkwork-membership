import type { AdminTeamSeatOverview } from './admin-team-seat-overview';

export interface AdminTeamSeatOverviewResponse {
  code: 0;
  data: unknown & { item: AdminTeamSeatOverview; };
  /** Server-owned request correlation id. */
  traceId: string;
}
