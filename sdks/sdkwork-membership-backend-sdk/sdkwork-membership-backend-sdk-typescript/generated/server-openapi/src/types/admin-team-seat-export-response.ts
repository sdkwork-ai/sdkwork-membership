import type { AdminTeamSeatExportResult } from './admin-team-seat-export-result';

export interface AdminTeamSeatExportResponse {
  code: 0;
  data: unknown & { item: AdminTeamSeatExportResult; };
  /** Server-owned request correlation id. */
  traceId: string;
}
