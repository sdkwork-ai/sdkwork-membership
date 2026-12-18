import type { SdkWorkPageDataTeamSeatBlacklistEntries } from './sdk-work-page-data-team-seat-blacklist-entries';

export interface TeamSeatBlacklistListResponse {
  code: 0;
  data: unknown & SdkWorkPageDataTeamSeatBlacklistEntries;
  /** Server-owned request correlation id. */
  traceId: string;
}
