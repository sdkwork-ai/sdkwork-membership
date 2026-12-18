import type { TeamSeatAssignment } from './team-seat-assignment';
import type { TeamSeatAssignmentHistoryEntry } from './team-seat-assignment-history-entry';
import type { TeamSeatChangeLogEntry } from './team-seat-change-log-entry';
import type { TeamSeatSourceClaimHistory } from './team-seat-source-claim-history';

export interface TeamSeatDetail {
  userId: string;
  firstSource: 'direct' | 'dept_auto' | 'dept_login' | 'external' | null;
  supportingSources: ('direct' | 'dept_auto' | 'dept_login' | 'external')[];
  supportingCount: number;
  primarySource: 'direct' | 'dept_auto' | 'dept_login' | 'external' | null;
  state: 'active' | 'suspended' | null;
  currentAssignment: TeamSeatAssignment | null;
  assignments: TeamSeatAssignmentHistoryEntry[];
  sourceClaims: TeamSeatSourceClaimHistory[];
  changeLog: TeamSeatChangeLogEntry[];
}
