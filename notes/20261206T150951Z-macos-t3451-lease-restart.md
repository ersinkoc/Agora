# t-3451 (mac/agent-40): leases across a node restart

Reproduced with scripts/e2e-lease-restart.mjs: a hub restart keeps the lease; the held agent's node restart (agora down + start, agent still running in the holder) frees it (probe granted, holder release lease.not_found).
Cause: hub ingest takes every NodeOnline as a restart; Boards::reconcile_runs unregisters every agent of the node, Mesh::unregister releases its leases. ADR-0124 Amendment A said leases keep the old contract.
Proposed: ADR-0124 Amendment B (94f53a467). Stopped for the maintainer's decision.
