import type { SdkWorkResourceDataAdminTeamSeatDetail } from './sdk-work-resource-data-admin-team-seat-detail';

export interface AdminTeamSeatDetailResponse {
  code: 0;
  data: unknown & SdkWorkResourceDataAdminTeamSeatDetail;
  /** Server-owned request correlation id. */
  traceId: string;
}
