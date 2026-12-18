import type { SdkWorkPageDataTeamSeatPolicies } from './sdk-work-page-data-team-seat-policies';

export interface TeamSeatPoliciesListResponse {
  code: 0;
  data: unknown & SdkWorkPageDataTeamSeatPolicies;
  /** Server-owned request correlation id. */
  traceId: string;
}
