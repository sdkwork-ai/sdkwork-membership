import type { AdminTeamSeatItem } from './admin-team-seat-item';

export interface AdminTeamSeatResponse {
  code: 0;
  data: unknown & { item: AdminTeamSeatItem; };
  /** Server-owned request correlation id. */
  traceId: string;
}
