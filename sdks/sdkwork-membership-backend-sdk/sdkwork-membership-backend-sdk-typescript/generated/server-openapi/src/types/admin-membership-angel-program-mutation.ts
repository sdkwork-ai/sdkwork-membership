/** Angel membership program update. `enabled` is required because the switch must be an explicit decision; `maxMembers` defaults to 0 (no cap). */
export interface AdminMembershipAngelProgramMutation {
  /** Whether angel packages may be purchased. */
  enabled: boolean;
  /** Maximum distinct active angel members; 0 means unlimited. */
  maxMembers?: string;
}
