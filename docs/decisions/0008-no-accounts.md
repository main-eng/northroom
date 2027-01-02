# ADR-0008: No accounts

- **Why:** sign-in is where people leave, and data never collected can't leak.
- **Rejected:**
  - Email or Google sign-in: nothing to protect.
  - Accounts to meter free generation: unbounded cost, and it invites duplicate accounts.
  - An install id: it tracks people who never agreed to it.
