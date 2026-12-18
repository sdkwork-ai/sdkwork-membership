/** Creates a department allocation policy. Auto allocates covered eligible members immediately under capacity; login only records the trigger. */
export interface AdminTeamSeatPolicyCreateCommand {
  organizationId: string;
  departmentId: string;
  allocationType: 'auto' | 'login';
}
