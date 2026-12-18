import type { SdkWorkResourceDataTeamSeatExportResult } from './sdk-work-resource-data-team-seat-export-result';

export interface TeamSeatsExportResponse {
  code: 0;
  data: unknown & SdkWorkResourceDataTeamSeatExportResult;
  /** Server-owned request correlation id. */
  traceId: string;
}
