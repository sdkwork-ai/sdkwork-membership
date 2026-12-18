import type { SdkWorkPageDataTeamSeatAuditEntries } from './sdk-work-page-data-team-seat-audit-entries';

export interface AdminTeamSeatAuditListResponse {
  code: 0;
  data: unknown & SdkWorkPageDataTeamSeatAuditEntries;
  /** Server-owned request correlation id. */
  traceId: string;
}
