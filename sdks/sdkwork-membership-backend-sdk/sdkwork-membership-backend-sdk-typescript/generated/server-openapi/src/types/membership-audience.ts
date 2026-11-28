/** Membership catalog audience. `personal` catalog rows serve a single user; `team` rows serve an organization with licensed seats. App catalog reads default to `personal`; admin reads return every audience unless filtered. */
export type MembershipAudience = 'personal' | 'team';
