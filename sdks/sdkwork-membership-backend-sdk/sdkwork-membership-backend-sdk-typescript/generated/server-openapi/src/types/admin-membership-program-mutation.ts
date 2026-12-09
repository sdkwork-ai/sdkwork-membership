import type { AdminMembershipProgramTierMutation } from './admin-membership-program-tier-mutation';
import type { MembershipProgramContactMutation } from './membership-program-contact-mutation';

/** Qualification program update. `enabled` is required; each optional tier entry sets that tier's cap (`0` = no cap). Omitting `tiers` changes only the switch. */
export interface AdminMembershipProgramMutation {
  enabled: boolean;
  tiers?: AdminMembershipProgramTierMutation[];
  contact?: MembershipProgramContactMutation;
}
