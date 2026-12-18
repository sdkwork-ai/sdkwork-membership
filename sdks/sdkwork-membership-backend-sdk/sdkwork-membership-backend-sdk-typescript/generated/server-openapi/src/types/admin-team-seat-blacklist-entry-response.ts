import type { AdminTeamSeatBlacklistEntry } from './admin-team-seat-blacklist-entry';

export interface AdminTeamSeatBlacklistEntryResponse {
  code: 0;
  data: unknown & { item: AdminTeamSeatBlacklistEntry; };
  /** Server-owned request correlation id. */
  traceId: string;
}
