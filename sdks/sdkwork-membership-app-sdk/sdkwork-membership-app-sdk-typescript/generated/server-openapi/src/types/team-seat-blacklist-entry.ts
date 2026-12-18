/** One active member blacklist entry inside a team seat pool. Blacklisting revokes all occupied grants and closes every active source claim (any source); removing the entry allows auto reallocation but never restores a released DIRECT or LOGIN claim. */
export interface TeamSeatBlacklistEntry {
  userId: string;
  reason?: string | null;
  state: 'active';
  addedByUserId: string;
  addedAt: string;
}
