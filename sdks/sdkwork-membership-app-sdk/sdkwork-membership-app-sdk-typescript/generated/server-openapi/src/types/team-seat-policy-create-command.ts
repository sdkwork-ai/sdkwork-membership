/** Creates a department allocation policy. An auto policy immediately allocates covered eligible members under capacity; a login policy creates no grant until an explicit login trigger. */
export interface TeamSeatPolicyCreateCommand {
  departmentId: string;
  allocationType: 'auto' | 'login';
}
