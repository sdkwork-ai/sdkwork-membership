import type { AdminTeamSeatUnmetCandidate } from './admin-team-seat-unmet-candidate';
import type { PageInfo } from './page-info';

export interface AdminTeamSeatUnmetCandidateListResponse {
  code: 0;
  data: unknown & { items: AdminTeamSeatUnmetCandidate[]; pageInfo: PageInfo; };
  /** Server-owned request correlation id. */
  traceId: string;
}
