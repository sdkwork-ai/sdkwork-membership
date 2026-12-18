/** Assigns one seat inside an organization. Capacity is always capped at seatsPurchased, including for legacy `flex_overflow` rows; a repeat assign for the same active subscription and user returns the existing assignment. The target must be an active organization member. */
export interface AdminTeamSeatAssignCommand {
  organizationId: string;
  /** IAM user id receiving the seat. */
  userId: string;
}
