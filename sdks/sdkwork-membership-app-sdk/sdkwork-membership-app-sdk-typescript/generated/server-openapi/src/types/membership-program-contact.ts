/** Enterprise WeChat contact for a qualification program. Null or absent fields mean that channel is not configured. */
export interface MembershipProgramContact {
  wecomQrUrl?: string | null;
  wecomId?: string | null;
  note?: string | null;
}
