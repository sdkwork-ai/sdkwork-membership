export interface AdminTeamSeatPolicyCommand {
  organizationId: string;
  /** Only `strict` can be enabled. `flex_overflow` is legacy and read-only; it is rejected as an update target with `invalid_seat_policy`. */
  seatPolicy: 'strict';
  autoAssignSeat?: boolean;
}
