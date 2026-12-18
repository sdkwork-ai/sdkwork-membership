import type { SdkWorkPageDataTeamSeatUnmetCandidates } from './sdk-work-page-data-team-seat-unmet-candidates';

export interface TeamSeatUnmetCandidatesListResponse {
  code: 0;
  data: unknown & SdkWorkPageDataTeamSeatUnmetCandidates;
  /** Server-owned request correlation id. */
  traceId: string;
}
