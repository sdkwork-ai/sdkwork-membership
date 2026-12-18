import type { AdminTeamSeatPolicy } from './admin-team-seat-policy';
import type { PageInfo } from './page-info';

export interface AdminTeamSeatPolicyListResponse {
  code: 0;
  data: unknown & { items: AdminTeamSeatPolicy[]; pageInfo: PageInfo; };
  /** Server-owned request correlation id. */
  traceId: string;
}
