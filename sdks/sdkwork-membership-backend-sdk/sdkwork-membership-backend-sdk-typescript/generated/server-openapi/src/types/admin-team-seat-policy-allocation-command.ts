/** Changes an existing policy allocation type. Existing claims keep their grant; a change to auto evaluates covered members immediately under capacity. */
export interface AdminTeamSeatPolicyAllocationCommand {
  organizationId: string;
  allocationType: 'auto' | 'login';
}
