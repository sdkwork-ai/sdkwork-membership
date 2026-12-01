import type { AdminTeamSeatReconciliation } from './admin-team-seat-reconciliation';

export interface AdminTeamSeatReconciliationResponse {
  code: 0;
  data: unknown & { item: AdminTeamSeatReconciliation; };
  /** Server-owned request correlation id. */
  traceId: string;
}
