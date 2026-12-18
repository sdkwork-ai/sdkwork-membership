import type { SdkWorkResourceDataAdminTeamSeatBulkReleaseResult } from './sdk-work-resource-data-admin-team-seat-bulk-release-result';

export interface AdminTeamSeatBulkReleaseResponse {
  code: 0;
  data: unknown & SdkWorkResourceDataAdminTeamSeatBulkReleaseResult;
  /** Server-owned request correlation id. */
  traceId: string;
}
