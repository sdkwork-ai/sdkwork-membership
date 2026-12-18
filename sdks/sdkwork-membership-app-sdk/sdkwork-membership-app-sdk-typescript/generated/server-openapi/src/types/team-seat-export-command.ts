export interface TeamSeatExportCommand {
  /** Optional name, username, email, phone or OneID search through the IAM scoped projection. */
  q?: string | null;
  /** Optional occupied-seat state filter. */
  state?: 'active' | 'suspended' | null;
  /** Only seats with an active claim of this source type. */
  source?: 'direct' | 'dept_auto' | 'dept_login' | 'external' | null;
}
