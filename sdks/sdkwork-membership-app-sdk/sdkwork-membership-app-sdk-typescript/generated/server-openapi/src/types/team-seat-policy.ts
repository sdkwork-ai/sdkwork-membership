/** One department allocation policy bound to the current team subscription. `auto` allocates covered members immediately; `login` allocates only when the explicit login trigger fires. `allocatedCount` counts occupied grants with an active claim from this policy; `unmetCount` counts covered eligible members an auto policy cannot seat because capacity is exhausted (always 0 for login policies). */
export interface TeamSeatPolicy {
  policyId: string;
  /** IAM-owned department id the policy is bound to. */
  departmentId: string;
  allocationType: 'auto' | 'login';
  state: 'active';
  createdByUserId: string;
  createdAt: string;
  updatedAt: string;
  /** Occupied grants (active or suspended) that have an active claim from this policy. */
  allocatedCount: number;
  /** Covered eligible members the auto policy cannot seat because capacity is exhausted. Always 0 for a login policy. */
  unmetCount: number;
}
