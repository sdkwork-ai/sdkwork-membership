/** Seat policy patch command. Only `strict` may be enabled; the legacy `flex_overflow` value stays readable on existing rows but is rejected as an update target with `invalid_seat_policy`. */
export interface TeamSeatPolicyCommand {
  /** Only `strict` can be enabled. `flex_overflow` is legacy and read-only. */
  seatPolicy: 'strict';
  autoAssignSeat: boolean;
}
