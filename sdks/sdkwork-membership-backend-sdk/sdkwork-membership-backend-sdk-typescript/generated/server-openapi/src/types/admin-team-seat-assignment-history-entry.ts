export interface AdminTeamSeatAssignmentHistoryEntry {
  assignmentId: string;
  seatNo: string;
  state: 'active' | 'suspended' | 'revoked';
  firstSource: 'direct' | 'dept_auto' | 'dept_login' | 'external' | null;
  assignedAt: string;
  assignedByUserId: string | null;
  revokedAt: string | null;
  revokedReason: string | null;
}
