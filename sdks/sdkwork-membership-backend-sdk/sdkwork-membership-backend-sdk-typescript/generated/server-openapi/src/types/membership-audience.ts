/** Membership catalog audience. `personal` catalog rows serve a single user; `team` rows serve an organization with licensed seats; `angel` rows sell an angel-investor qualification to a single user. App catalog reads default to `personal`; admin reads return every audience unless filtered. */
export type MembershipAudience = 'personal' | 'team' | 'angel';
