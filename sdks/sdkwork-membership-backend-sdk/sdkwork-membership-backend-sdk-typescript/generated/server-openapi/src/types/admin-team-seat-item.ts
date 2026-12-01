/** One active organization seat assignment. Membership owns the assignment row; live member profile data stays IAM-owned and is composed by the caller. */
export interface AdminTeamSeatItem {
  /** IAM user id the seat is assigned to. */
  userId: string;
  /** IAM organization membership row id snapshotted at assignment time. */
  membershipId?: string | null;
  seatNo: string;
  assignedAt: string;
  memberDisplayName?: string | null;
  assignedByUserId?: string | null;
}
