/** Explicit LOGIN/use trigger for one organization member. It allocates a DEPT_LOGIN grant only when an active login policy covers the member, the member has no occupied grant, capacity remains, and the pool is active; it refuses an expired/suspended pool or exhausted capacity. */
export interface TeamSeatLoginCommand {
  userId: string;
}
