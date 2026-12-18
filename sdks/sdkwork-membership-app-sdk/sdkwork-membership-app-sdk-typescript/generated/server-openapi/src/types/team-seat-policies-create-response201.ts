import type { SdkWorkResourceDataTeamSeatPolicy } from './sdk-work-resource-data-team-seat-policy';

export interface TeamSeatPoliciesCreateResponse201 {
  code: 0;
  data: unknown & SdkWorkResourceDataTeamSeatPolicy;
  /** Server-owned request correlation id. */
  traceId: string;
}
