# ADR-0009: Free, and generates nothing

- **Why:** usage costs grow with users and nobody pays them. The agent already picks the model.
  Billing code is the hardest to keep correct.
- **Rejected:**
  - A prepaid balance: needs accounts and a database.
  - Free hosted generation: anyone can spend it.
  - People's API keys in the app: that rebuilds the agent.
  - Subscriptions: they charge loyal users most, and their rules breed bugs.
