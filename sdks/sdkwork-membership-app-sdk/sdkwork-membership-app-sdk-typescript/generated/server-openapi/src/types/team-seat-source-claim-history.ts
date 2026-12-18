export interface TeamSeatSourceClaimHistory {
  claimId: string;
  assignmentId: string;
  sourceType: 'direct' | 'dept_auto' | 'dept_login' | 'external';
  policyId: string | null;
  departmentId: string | null;
  state: 'active' | 'released' | 'revoked';
  createdAt: string;
  closedAt: string | null;
  closeReason: string | null;
}
