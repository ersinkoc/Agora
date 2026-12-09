# Fleet map

Open **Office → Map**. Use **Machines** to see agents beside their machines, with helpers one step further out from the agent that started
them. Use **Projects** to see the agents on each project, with their machine shown below their name. Agents without a project sit under
**Other**. A project opens its board when it has one, or its agent list. A machine or agent opens its own view.

The Map initially shows **Projects** when more than one project is visible, and **Machines** otherwise. The window remembers which view
you choose on this device. **Labels** controls agent names. **All** fits as many as it can, **Busiest** shows working agents and agents
that need you, and **None** leaves the group names. The map places labels for agents that need you first. A **+N** by a group counts
agents whose names or markers were folded. When a group name cannot fit beside its marker, a numbered key below the map pairs them.
Every visible marker has an accessible name and a tooltip.

The lines connect each item to its parent. An agent's ring shows its state. Messages appear as moving dots and tasks and handoffs as
moving cards. With reduced motion, the destination briefly lights up.

See [ADR-0129](../adr/0129-a-live-map-of-the-fleet.md) for the radial layout and animation budget.

## Screens

Both layouts show the same three machines, four projects, and 20 agents.

| Width | Machines | Projects |
| --- | --- | --- |
| 1440 | [Dark](screens/fleet-map/machines-1440-dark.png), [light](screens/fleet-map/machines-1440-light.png) | [Dark](screens/fleet-map/projects-1440-dark.png), [light](screens/fleet-map/projects-1440-light.png) |
| 1024 | [Dark](screens/fleet-map/machines-1024-dark.png), [light](screens/fleet-map/machines-1024-light.png) | [Dark](screens/fleet-map/projects-1024-dark.png), [light](screens/fleet-map/projects-1024-light.png) |
| 390 | [Dark](screens/fleet-map/machines-390-dark.png), [light](screens/fleet-map/machines-390-light.png) | [Dark](screens/fleet-map/projects-390-dark.png), [light](screens/fleet-map/projects-390-light.png) |
