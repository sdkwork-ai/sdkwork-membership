import type { AdminMembershipAngelProgramItem } from './admin-membership-angel-program-item';

export interface AdminMembershipAngelProgramResponse {
  code: 0;
  data: unknown & { item: AdminMembershipAngelProgramItem; };
  /** Server-owned request correlation id. */
  traceId: string;
}
