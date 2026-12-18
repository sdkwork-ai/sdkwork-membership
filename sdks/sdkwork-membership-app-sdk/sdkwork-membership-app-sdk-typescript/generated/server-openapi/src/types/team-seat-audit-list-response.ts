import type { SdkWorkPageDataTeamSeatAuditEntries } from './sdk-work-page-data-team-seat-audit-entries';

export interface TeamSeatAuditListResponse {
  code: 0;
  data: unknown & SdkWorkPageDataTeamSeatAuditEntries;
  /** Server-owned request correlation id. */
  traceId: string;
}
