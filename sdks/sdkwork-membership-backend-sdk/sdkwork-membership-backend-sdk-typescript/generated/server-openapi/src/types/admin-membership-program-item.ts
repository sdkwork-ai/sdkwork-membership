import type { AdminMembershipProgramTier } from './admin-membership-program-tier';
import type { MembershipProgramAudience } from './membership-program-audience';
import type { MembershipProgramContact } from './membership-program-contact';

/** Operator-facing qualification program: the audience, the sale switch, and every tier's cap and joined count. */
export interface AdminMembershipProgramItem {
  audience: MembershipProgramAudience;
  enabled: boolean;
  tiers: AdminMembershipProgramTier[];
  updatedAt: string;
  contact: MembershipProgramContact;
}
