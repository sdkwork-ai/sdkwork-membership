import type { SdkWorkResourceDataTeamSeatBlacklistEntry } from './sdk-work-resource-data-team-seat-blacklist-entry';

export interface TeamSeatBlacklistCreateResponse201 {
  code: 0;
  data: unknown & SdkWorkResourceDataTeamSeatBlacklistEntry;
  /** Server-owned request correlation id. */
  traceId: string;
}
