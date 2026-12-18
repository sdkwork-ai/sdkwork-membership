import type { AdminTeamSeatBlacklistEntry } from './admin-team-seat-blacklist-entry';
import type { PageInfo } from './page-info';

export interface AdminTeamSeatBlacklistListResponse {
  code: 0;
  data: unknown & { items: AdminTeamSeatBlacklistEntry[]; pageInfo: PageInfo; };
  /** Server-owned request correlation id. */
  traceId: string;
}
