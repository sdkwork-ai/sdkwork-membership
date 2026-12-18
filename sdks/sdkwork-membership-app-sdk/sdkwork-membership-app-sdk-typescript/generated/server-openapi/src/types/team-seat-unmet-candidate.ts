/** One covered, eligible member an auto policy could not seat. Reading this projection never creates a claim, grant or seat. */
export interface TeamSeatUnmetCandidate {
  policyId: string;
  /** The policy's IAM department id. */
  departmentId: string;
  allocationType: 'auto';
  userId: string;
  /** The member's deepest assigned department within the policy coverage. */
  memberDepartmentId: string;
  reason: 'capacity_exhausted';
}
