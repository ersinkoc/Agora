# 2026-12 six places: sheets

The target of [ADR-0024 Amendment C](../../../adr/0024-simplicity-and-visual-quality.md) (concept A, accepted 2026-12-19, t-11020).
It has six places: Home, Agents, Projects, Team chat, Machines and Settings. Every place shows a list with the chosen item's detail beside it,
and a thing's settings sit with the thing. The sheets are a drawing on the window's own tokens (`apps/web/src/design/tokens.css`),
font and icons, with the demo's content. They are not screens of main.
`index.html?screen=<name>&theme=dark|light&lang=en|tr` draws one; below 700 px it draws the phone. `shoot.mjs` makes the shots.

| Screen | What it shows | 1440 | 1024 | Phone (390) |
| --- | --- | --- | --- | --- |
| Home | The queue: Needs you, Review, Unread to me, Overview; the chosen request with Allow and Deny; the right sidebar folded | [dark](home-1440-dark.png) · [light](home-1440-light.png) · [tr](home-1440-dark-tr.png) | [dark](home-1024-dark.png) · [light](home-1024-light.png) | [dark](home-390-dark.png) · [light](home-390-light.png) · [tr](home-390-light-tr.png) |
| A project, Overview | Needs you and Review first, then agents, tasks, changes and tokens; the tab bar with Settings last | [dark](project-1440-dark.png) · [light](project-1440-light.png) · [tr](project-1440-dark-tr.png) | [dark](project-1024-dark.png) · [light](project-1024-light.png) | [dark](project-390-dark.png) · [light](project-390-light.png) |
| A project, Tasks | Filter chips above the columns; Review never cut off | [dark](tasks-1440-dark.png) · [light](tasks-1440-light.png) | [dark](tasks-1024-dark.png) · [light](tasks-1024-light.png) | — |
| All machines | Health in three lanes, Plans, Map; Update all | [dark](machines-1440-dark.png) · [light](machines-1440-light.png) | [dark](machines-1024-dark.png) · [light](machines-1024-light.png) | [dark](machines-390-dark.png) · [light](machines-390-light.png) |
| A machine, Settings | The machine's own settings with "Applies to"; its tabs | [dark](machine-1440-dark.png) · [light](machine-1440-light.png) · [tr](machine-1440-dark-tr.png) | [dark](machine-1024-dark.png) · [light](machine-1024-light.png) | — |
| Settings | This window, You, Your Agora; "Applies to" | [dark](settings-1440-dark.png) · [light](settings-1440-light.png) | [dark](settings-1024-dark.png) · [light](settings-1024-light.png) | — |
| Agents | Unchanged in kind: the list and an agent's panes, Start an agent on top | [dark](agents-1440-dark.png) · [light](agents-1440-light.png) | [dark](agents-1024-dark.png) · [light](agents-1024-light.png) | — |

The shared parts the build slices take from here (S2, t-11049):
- the list with its overview row first and filter chips above it;
- the detail's header with one primary action;
- the tab bar, with Settings at its end;
- the "Applies to" line;
- the phone's bar of five places, with Settings in Home's header.
Team chat keeps today's look until t-11057.
