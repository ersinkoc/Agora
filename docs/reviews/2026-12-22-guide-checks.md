# Guide checks for 0.3.94 (t-13521)

Read against 7979a7389. Checked command forms against the local 0.3.93 help and candidate source,
window labels against English and Turkish Fluent files and component code, and relative links against
files and headings. All user steps in the table were read only. The commands actually run were
`agora --version`, `agora --help` and `agora hub --help`, plus static checks of local links, labels
and examples. No service changes, sign-ins, or new provider runs.

| Guide | Steps checked | Finding | Correction |
| --- | --- | --- | --- |
| Guides index | 15 destinations and manual links | None found | — |
| Install | Install, PowerShell paths, setup, window, update, restart, removal | Wrong: restart and removal imply every agent stays alive | Qualify by keeper and link to confinement table |
| Start an agent | Folder, launch, history, resume, limits and account commands | Out of date: conditional Antigravity support and version-specific Claude instructions | Cover both shipped manifests and Windows |
| Add a machine | Listen, pair, join, follow, standby | Wrong: nested code spans break the restart instructions | Give the restart sequence once |
| Board | Create, give, quota, review, parent notice | None found | — |
| Team | Roles, project grants, invitation, trust and revoke | None found | — |
| Remote hub | Owner invitation, QR, Tailscale, public address, proxy | Out of date: old release numbers stand in for availability | Explain fingerprint and read-only card |
| Share the skill | Sharing, agent discovery, manual example | None found | — |
| Flow trial (Turkish) | Ten steps against the default template and UI | None found | — |
| Flow permission | Three choices, local dialog, commands and policy | None found | — |
| Hub operations | Backup, restore, export, takeover and follow | None found | — |
| Usage | Matching windows, account decisions and limits | None found | — |
| Conversation download | History, earlier session, file and cutoffs | None found | — |
| Frame colours | Machine and project choice, sync and availability | None found | — |
| Confined agents | Keepers by platform, settings and diagnostics | Wrong: Windows confined chat cannot start | Correct Windows cell |
| WrongStack | Host probe, messages, session changes and resume | Wrong: project change grouped with session changes | Corrected in `6782a7bbd` with ADR-0190 Amendment F |
| Get started | Setup, UI, joining, status and shutdown | Missing resume question, wrong default UI, stale CLI excerpts and shutdown behavior | Align with frontdoor.rs, cli.ftl and holder rules |
| Capabilities | Command examples, links and keeper matrix | Out of date: Windows kept terminals and Linux confined chat | Correct rows for ADR-0079 and ADR-0093 |

Unverified externally: vendor screens, actual account flows, installer downloads and live remote providers.
The Linux WrongStack observation came from the other machine. No new maintainer decision identified.
