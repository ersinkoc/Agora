# Fleet map

Open the Office and choose **3D**, **Plan** or **Map**. Desktop starts in 3D and a phone starts in Plan. Each remembers its last choice separately. The direct link `#/machines/map` opens Map for that visit.

## Plan and search

Plan works without a 3D scene. Choose a machine to see its floors or open a project on its card. The search field, project selector and **State** menu share a row. Search by machine, project or agent. Press Enter to visit the first match. Choose **Needs you** or **On a break** in State. Select the active filter to clear it. With an empty search and no state filter, the machine list returns.

**Messages** opens the activity feed from the scene controls or under **Between buildings** in Plan. The sender and recipient links remain available without graphics. **Show route** opens 3D. On a phone the summary below the scene names the first agent waiting for you. Tap it to open the directory. Visiting a place opens it too. Answer still takes you to the agent on a phone.

## Map

Open **Office → Map**. Use **Machines** to see agents beside their machines, with helpers one step further out from the agent that started
them. Use **Projects** to see the agents on each project, with their machine shown below their name. Agents without a project sit under
**Other**. A project opens its board when it has one, or its agent list. A machine or agent opens its own view.

The Map initially shows **Projects** when more than one project is visible, and **Machines** otherwise. The window remembers which view
you choose on this device. **Labels** controls agent names. **All** fits as many as it can, **Busiest** shows working agents and agents
that need you, and **None** leaves the group names. The map makes room for larger labels as you increase the text size. Fewer names may fit.
The map places labels for agents that need you first. A **+N** by a group counts
agents whose names or markers were folded. When a group name cannot fit beside its marker, a numbered key below the map pairs them.
Every visible marker has an accessible name and a tooltip.

The lines connect each item to its parent. An agent's ring shows its state. Messages appear as moving dots and tasks and handoffs as
moving cards. With reduced motion, the destination briefly lights up.

See [ADR-0129](../adr/0129-a-live-map-of-the-fleet.md) for the radial layout and animation budget.

## Team

Where a project has a board, the Map's tools row starts with **Fleet** and **Team**, and the window remembers the choice on this device
(t-5807). **Team** draws one project's team from the top down: the owner (**You · owner** in the owner's window, **Owner** elsewhere), the
leader, then one column per role in the team's order, and the project's agents without a role under **No role**. Without a leader, a
dashed box in its place says so; the roles are given in the board's **Team** tab. Each card has the agent's name, its state, its kind and
machine, its model and effort, the board task it holds (which opens the board), and how many files it holds (their paths are the
tooltip). **This run** marks a role bound to the run you see now. A card for an agent that is not running is dimmed, never hidden. The
lines are drawn under the cards from where the cards are, so a narrow window wraps the columns, and the lines to a wrapped row go round
through the gaps, never behind a card. Below about 36rem the columns stack, and the model, machine and work lines drop first.

**Project**, **Machine** and **Running only** narrow what is drawn; the leader always stays, so a narrowed team keeps its head. One card
takes Tab; the arrow keys move to the nearest card in that direction, and Enter opens the agent. The same team always draws the same
picture.

## Screens

Both layouts show the same three machines, four projects, and 20 agents.

| Width | Machines | Projects |
| --- | --- | --- |
| 1440 | [Dark](screens/fleet-map/machines-1440-dark.png), [light](screens/fleet-map/machines-1440-light.png) | [Dark](screens/fleet-map/projects-1440-dark.png), [light](screens/fleet-map/projects-1440-light.png) |
| 1024 | [Dark](screens/fleet-map/machines-1024-dark.png), [light](screens/fleet-map/machines-1024-light.png) | [Dark](screens/fleet-map/projects-1024-dark.png), [light](screens/fleet-map/projects-1024-light.png) |
| 390 | [Dark](screens/fleet-map/machines-390-dark.png), [light](screens/fleet-map/machines-390-light.png) | [Dark](screens/fleet-map/projects-390-dark.png), [light](screens/fleet-map/projects-390-light.png) |

## 3D Office

- An agent's name label has its identity beside it, following this device's **Logo / Character / Emoji** preference. The character is a screen-facing mark; the state shape, name and scene ring still show what the agent is doing. This uses the existing label limits: four by default (two on a narrow stage), and at most nine desks with **All**. It adds no desks or labels for the remaining crowd.

- The trim and the dot beside each online building's name use its machine colour. A light on the roof marks a machine where an agent needs you, even if the request is on a lower floor. It stays steady when motion is paused or reduced. Offline buildings have dark floors and a dashed label.

- In the campus view, a working agent has a wide, steady bar above its head. The shape distinguishes work from idle even with motion paused or reduced. Inside a floor, the small light leaves the monitor visible. See the [campus check](../reviews/2026-12-25-campus-working.md).

- **Time** (`Local time` default, **Day**, **Evening**, **Night**, remembered per device) smoothly shifts the sky, directional sun/moon lighting, and active building window glow without rebuilding the scene.
- **Tour** steps the camera across up to eight visible stops (`Needs you` first, then `Working`, or online buildings when idle) with a caption and `N more in the directory` when capped; `Esc`, any camera input, or **Stop tour** ends it, and `prefers-reduced-motion` cuts instead of flying.
