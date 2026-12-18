import type { SdkWorkResourceDataTeamSeatBulkReleaseResult } from './sdk-work-resource-data-team-seat-bulk-release-result';

export interface TeamSeatsBulkReleaseResponse {
  code: 0;
  data: unknown & SdkWorkResourceDataTeamSeatBulkReleaseResult;
  /** Server-owned request correlation id. */
  traceId: string;
}
