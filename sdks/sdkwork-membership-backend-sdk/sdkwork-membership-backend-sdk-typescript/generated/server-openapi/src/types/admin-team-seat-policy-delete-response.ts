import type { AdminTeamSeatPolicyDeleteResult } from './admin-team-seat-policy-delete-result';

export interface AdminTeamSeatPolicyDeleteResponse {
  code: 0;
  data: unknown & { item: AdminTeamSeatPolicyDeleteResult; };
  /** Server-owned request correlation id. */
  traceId: string;
}
