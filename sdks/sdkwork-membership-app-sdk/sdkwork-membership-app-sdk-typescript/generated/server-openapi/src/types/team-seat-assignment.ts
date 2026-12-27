/** One occupied organization seat assignment (active or suspended). Both states occupy a licensed seat and count in seatsUsed; only active rows carry a usable entitlement. The effective supporting source claims are exposed as supportingSources/supportingCount/primarySource: multiple claims support the same single occupied grant. Member identity, role, and contact data stay IAM-owned and are composed by the caller from the IAM roster. */
export interface TeamSeatAssignment {
  /** Membership seat-assignment row id; the usage attribution key for this grant. */
  assignmentId: string;
  /** IAM user id the seat is assigned to. */
  userId: string;
  /** IAM organization membership row id snapshotted at assignment time. */
  membershipId?: string;
  seatNo: number;
  assignedAt: string;
  /** `active` is a usable seat entitlement. `suspended` is the retained placeholder for a seat whose team subscription expired after grace: the seat still occupies capacity and is restored to active only after renewal revalidation passes (or is released/revoked). Optional for legacy readers; the service always returns it. */
  state?: 'active' | 'suspended';
  /** Distinct active source types supporting this occupied grant, in display-priority order (DIRECT > DEPT_AUTO > DEPT_LOGIN > EXTERNAL). A claim never adds a seat count. */
  supportingSources?: ('direct' | 'dept_auto' | 'dept_login' | 'external')[];
  /** Number of distinct active source types (`supportingSources.length`). */
  supportingCount?: number;
  /** Display-primary source; the first entry of supportingSources. */
  primarySource?: 'direct' | 'dept_auto' | 'dept_login' | 'external' | null;
  /** Immutable first acquisition source persisted on the grant (the earliest source claim, including one that has since closed). */
  firstSource?: 'direct' | 'dept_auto' | 'dept_login' | 'external' | null;
  /** Scoped live IAM display name. */
  memberName?: string | null;
  /** Scoped IAM username. */
  memberUsername?: string | null;
  /** Scoped IAM OneID subject. */
  memberOneId?: string | null;
  /** Scoped IAM email masked by membership before it reaches the wire. */
  memberEmail?: string | null;
  /** Scoped IAM phone masked by membership before it reaches the wire. */
  memberPhone?: string | null;
}
