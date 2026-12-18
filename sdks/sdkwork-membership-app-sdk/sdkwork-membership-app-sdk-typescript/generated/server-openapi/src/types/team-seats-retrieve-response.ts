import type { SdkWorkResourceDataTeamSeatDetail } from './sdk-work-resource-data-team-seat-detail';

export interface TeamSeatsRetrieveResponse {
  code: 0;
  data: unknown & SdkWorkResourceDataTeamSeatDetail;
  /** Server-owned request correlation id. */
  traceId: string;
}
