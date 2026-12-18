/** Changes an existing department policy allocation type. Existing claims keep their occupied grant; a change to auto immediately evaluates covered members under capacity. */
export interface TeamSeatPolicyAllocationCommand {
  allocationType: 'auto' | 'login';
}
