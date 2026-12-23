# What an agent asks and what Team chat shows (t-13509)

Date: 2026-12-23, agent-36, macOS 27.2 (Apple M4). The second part of t-13509; the first is [Files and Changes](2026-12-22-files-and-changes.md).
A real hub and node, a window at 1280 and at a phone's width, both themes. The agent was a stand-in that speaks the Agent Client Protocol
and raised permission requests of nine shapes the protocol allows; for each the check compared what the card said with what the agent
meant and with the answer it got.

## Requests

| | What a person saw | Now |
| --- | --- | --- |
| F518952 | A card showed a command and not that the request also held another folder or other settings. | A line names what the short form leaves out. |
| F518953 | A command inside another field, or a field written twice, could be shown as the request. | Only the request's own fields count; one written twice is shown as it came. |
| F518954 | A request that only pointed at an earlier call said "permission". | It shows that call's command or files; when nothing is known, the card says so. |
| F518955 | "Edit src/a.ts" for a call that would also change `/etc/passwd`. | Every file is named. The phone also says when a request was shortened. |
| F518956 | "Which database should I drop?" with two answers: Allow sent the first and the card did not say so. | The answers are listed, and the card says which one Allow gives. Names that cannot be told apart are refused. |
| F518957 | A plan as raw data, cut at 300 characters. | Plain text, up to 4 KiB, with the answers under it. |

## Team chat and search

| | What a person saw | Now |
| --- | --- | --- |
| F518762 to F518766 | A message drawn differently from how it was sent; results of agents missing or taken for activity. | Shown as sent; no result is hidden. |
| F518950 | A search missed names with I or İ on a Turkish computer. | One comparison of letters in every search. |
| F518951 | An emoji of several parts came out as codes. | It is one emoji; hidden characters in code still show as codes. |

## Left

- A person can choose only the answer Allow gives. Choosing another needs the options by name in the protocol (ADR-0200, option D).
- One "allow" and one "reject" with names of their own ("The production one", "The test one") are not named on the card.
- A hook's or an adapter's request does not pass through the bridge's envelope; see `docs/backlog/follow-ups.md`.
- Not tried: real agents of each maker, a real phone, a request with images.
