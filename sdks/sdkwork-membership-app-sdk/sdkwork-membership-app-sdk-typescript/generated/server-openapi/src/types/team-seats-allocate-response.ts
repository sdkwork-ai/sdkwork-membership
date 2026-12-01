import type { TeamSeatAssignment } from './team-seat-assignment';

export interface TeamSeatsAllocateResponse {
  code: 0;
  data: unknown & { items: TeamSeatAssignment[]; };
  /** Server-owned request correlation id. */
  traceId: string;
}
