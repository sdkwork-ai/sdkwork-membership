import type { AppMembershipProgramTier } from './app-membership-program-tier';
import type { MembershipProgramAudience } from './membership-program-audience';
import type { MembershipProgramContact } from './membership-program-contact';

/** Public qualification program: the audience, the sale switch, and every tier's cap, joined count, and purchasability. */
export interface AppMembershipProgramItem {
  audience: MembershipProgramAudience;
  enabled: boolean;
  tiers: AppMembershipProgramTier[];
  contact: MembershipProgramContact;
}
