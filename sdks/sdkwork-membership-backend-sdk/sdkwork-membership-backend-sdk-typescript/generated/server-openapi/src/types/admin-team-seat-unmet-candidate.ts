/** One covered eligible member an auto policy could not seat. Read-only; never consumes a seat. */
export interface AdminTeamSeatUnmetCandidate {
  policyId: string;
  departmentId: string;
  allocationType: 'auto';
  userId: string;
  memberDepartmentId: string;
  reason: 'capacity_exhausted';
}
