export interface AdminTeamSeatPolicyCommand {
  organizationId: string;
  seatPolicy: 'strict' | 'flex_overflow';
  autoAssignSeat?: boolean;
}
