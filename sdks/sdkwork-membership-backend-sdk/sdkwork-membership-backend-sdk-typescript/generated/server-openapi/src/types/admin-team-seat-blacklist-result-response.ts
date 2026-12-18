import type { AdminTeamSeatBlacklistResult } from './admin-team-seat-blacklist-result';

export interface AdminTeamSeatBlacklistResultResponse {
  code: 0;
  data: unknown & { item: AdminTeamSeatBlacklistResult; };
  /** Server-owned request correlation id. */
  traceId: string;
}
