/** Assigns one seat inside an organization. Capacity follows the subscription seatPolicy; the target must be an active organization member. */
export interface AdminTeamSeatAssignCommand {
  organizationId: string;
  /** IAM user id receiving the seat. */
  userId: string;
}
