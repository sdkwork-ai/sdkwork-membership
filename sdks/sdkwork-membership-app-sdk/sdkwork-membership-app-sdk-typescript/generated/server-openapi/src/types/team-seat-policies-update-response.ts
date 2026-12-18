import type { SdkWorkResourceDataTeamSeatPolicy } from './sdk-work-resource-data-team-seat-policy';

export interface TeamSeatPoliciesUpdateResponse {
  code: 0;
  data: unknown & SdkWorkResourceDataTeamSeatPolicy;
  /** Server-owned request correlation id. */
  traceId: string;
}
