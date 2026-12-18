import type { AdminTeamSeatPolicy } from './admin-team-seat-policy';

export interface AdminTeamSeatPolicyResponse {
  code: 0;
  data: unknown & { item: AdminTeamSeatPolicy; };
  /** Server-owned request correlation id. */
  traceId: string;
}
