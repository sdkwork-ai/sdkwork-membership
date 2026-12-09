/** Enterprise WeChat contact update. Empty or omitted fields clear that channel; omitting `contact` keeps the saved contact. */
export interface MembershipProgramContactMutation {
  wecomQrUrl?: string;
  wecomId?: string;
  note?: string;
}
