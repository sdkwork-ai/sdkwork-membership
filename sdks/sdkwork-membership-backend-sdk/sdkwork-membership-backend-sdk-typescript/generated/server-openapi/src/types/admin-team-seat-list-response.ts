import type { AdminTeamSeatItem } from './admin-team-seat-item';
import type { PageInfo } from './page-info';

export interface AdminTeamSeatListResponse {
  code: 0;
  data: unknown & { items: AdminTeamSeatItem[]; pageInfo: PageInfo; };
  /** Server-owned request correlation id. */
  traceId: string;
}
