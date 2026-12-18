/** One department allocation policy bound to an organization's team subscription. `allocatedCount` is the number of occupied grants with an active claim from this policy; `unmetCount` is the covered eligible member count an auto policy cannot seat because capacity is exhausted (always 0 for login). */
export interface AdminTeamSeatPolicy {
  policyId: string;
  departmentId: string;
  allocationType: 'auto' | 'login';
  state: 'active';
  createdByUserId: string;
  createdAt: string;
  updatedAt: string;
  allocatedCount: string;
  unmetCount: string;
}
