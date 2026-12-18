import type { PageInfo } from './page-info';
import type { TeamSeatPolicy } from './team-seat-policy';

/** Typed page data wrapper for the team seat department policies. */
export interface SdkWorkPageDataTeamSeatPolicies {
  items: TeamSeatPolicy[];
  pageInfo: PageInfo;
}
