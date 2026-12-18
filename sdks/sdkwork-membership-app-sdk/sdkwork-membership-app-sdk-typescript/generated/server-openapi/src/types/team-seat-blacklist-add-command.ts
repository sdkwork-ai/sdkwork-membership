/** Adds one active organization member to the pool blacklist. The member's occupied grants are revoked and every active claim is closed immediately. */
export interface TeamSeatBlacklistAddCommand {
  userId: string;
  reason?: string | null;
}
