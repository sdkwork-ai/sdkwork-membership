import type { AdminTeamSeatAssignmentHistoryEntry } from './admin-team-seat-assignment-history-entry';
import type { AdminTeamSeatItem } from './admin-team-seat-item';
import type { TeamSeatChangeLogEntry } from './team-seat-change-log-entry';
import type { TeamSeatSourceClaimHistory } from './team-seat-source-claim-history';

export interface AdminTeamSeatDetail {
  userId: string;
  firstSource: 'direct' | 'dept_auto' | 'dept_login' | 'external' | null;
  supportingSources: ('direct' | 'dept_auto' | 'dept_login' | 'external')[];
  supportingCount: string;
  primarySource: 'direct' | 'dept_auto' | 'dept_login' | 'external' | null;
  state: 'active' | 'suspended' | null;
  currentAssignment: AdminTeamSeatItem | null;
  assignments: AdminTeamSeatAssignmentHistoryEntry[];
  sourceClaims: TeamSeatSourceClaimHistory[];
  changeLog: TeamSeatChangeLogEntry[];
}
