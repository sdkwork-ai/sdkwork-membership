import type { AdminMembershipProgramItem } from './admin-membership-program-item';

export interface AdminMembershipProgramResponse {
  code: 0;
  data: unknown & { item: AdminMembershipProgramItem; };
  /** Server-owned request correlation id. */
  traceId: string;
}
