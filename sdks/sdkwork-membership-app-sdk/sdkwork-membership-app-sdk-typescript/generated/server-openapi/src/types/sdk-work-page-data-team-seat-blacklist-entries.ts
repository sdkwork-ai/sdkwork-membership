import type { PageInfo } from './page-info';
import type { TeamSeatBlacklistEntry } from './team-seat-blacklist-entry';

/** Typed page data wrapper for the active team seat blacklist. */
export interface SdkWorkPageDataTeamSeatBlacklistEntries {
  items: TeamSeatBlacklistEntry[];
  pageInfo: PageInfo;
}
