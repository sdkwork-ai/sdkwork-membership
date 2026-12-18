import type { PageInfo } from './page-info';
import type { TeamSeatUnmetCandidate } from './team-seat-unmet-candidate';

/** Typed page data wrapper for the read-only unmet auto-policy candidates. */
export interface SdkWorkPageDataTeamSeatUnmetCandidates {
  items: TeamSeatUnmetCandidate[];
  pageInfo: PageInfo;
}
