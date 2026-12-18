import type { SdkWorkResourceDataTeamSeatOverview } from './sdk-work-resource-data-team-seat-overview';

export interface TeamSeatOverviewRetrieveResponse {
  code: 0;
  data: unknown & SdkWorkResourceDataTeamSeatOverview;
  /** Server-owned request correlation id. */
  traceId: string;
}
