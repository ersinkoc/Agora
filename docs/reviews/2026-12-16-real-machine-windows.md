# Windows real-machine run on 2026-12-16

WHITE ran 0.3.79 on Windows 11 Pro x64 build 26300, AMD Ryzen 9 9950X3D.
The driver used PowerShell 7.7.0, Windows PowerShell 5.1 and Git Bash.
Playwright drove headless Chrome 158.0.8127.109 at 1440×900 and 100% scale unless a row specifies another size.

**25 pass, 36 partial, 1 fail, 23 skip.** Partial means a named part of the [checklist](real-machine-checklist.md) remains unverified.
The failure has board card t-9065. This run covers the web window, terminal and CLI. It leaves the desktop app and running installation untouched.

## Method

Copied the installed executable (SHA-256 `09eaf236cd0323faa5736fee90b03eb7c41ee6a4dd46fdee5b93d6159f4cb92a`).
Built agora-fake-agent with Cargo --locked from v0.3.79 (13b57308e2d3559059626bdf0a9a595703afb328).
Service tests used disposable homes, loopback hubs and synthetic projects. Multiple nodes were separate processes on WHITE.
The release scripts used the embedded window with Windows path, shell and executable adjustments.
The clone fixture used local HTTPS. Updater fixtures used stand-ins. No provider login, desktop install or node update took place.

## Results

| Check | Result | Observation and limits |
| --- | --- | --- |
| RM-01 | skip | Linux and macOS only. |
| RM-02 | pass | PowerShell wrote hello to a.txt and Git listed it as untracked. The named pipe listed agents. See RM-34 and RM-53 for continuity and resizing. |
| RM-03 | pass | Three distinct machines appeared online with three Shells despite sharing a Windows hostname. |
| RM-04 | partial | After suspending the disposable node for 60 s, the machine list showed offline with last seen at 24.84 s and online 1.06 s after resume. Shell remained listed. No interactive reply check. |
| RM-05 | partial | Forgot offline rm-two with confirmation. The old-machine sweep found none. No 24-hour aging run. |
| RM-06 | partial | Fresh interactive setup chose a local hub and connected WHITE on loopback with UI disabled. Startup registration omitted. |
| RM-07 | partial | Explicit loopback join as rm-two matched both numbers and the CA fingerprint. Pairing closed automatically. LAN discovery untested. |
| RM-08 | skip | No disposable SSH host. |
| RM-09 | skip | No separate direct-path target. |
| RM-10 | partial | Update check found 0.3.79 current. No installation. |
| RM-11 | partial | Screen fixture went from working through blocked to idle. A real program needs the person. |
| RM-12 | partial | Fake ACP plan finished idle and ask blocked. See RM-44. Real providers need the person. |
| RM-13 | partial | Local adapter returned its folder and went idle. Ask blocked. No signed registry install. |
| RM-14 | pass | The probe reported the selected folder and then its own managed worktree rm-probe-1a27e47446f3. Closed the fixture. |
| RM-15 | pass | “Skips permissions” required “Skip permissions” before launch. Only then did the fixture report --fake-skip-permissions. The risk chip said “Runs without asking”. The default launch had neither chip nor flag. |
| RM-16 | partial | Launch passed --fake-model m1 and --fake-effort high. Helper defaults untested. |
| RM-17 | skip | Account sign-in needs the person. |
| RM-18 | partial | Doctor listed 55 descriptions. Installing actual programs needs the person. |
| RM-19 | partial | TUI start reported agent.program_missing for rm-no-such-program. No installation attempted. |
| RM-20 | pass | After forced stops of disposable processes, tested ask and automatic resume. Agents 5, 6, 9 and 12 returned while Shell stayed interrupted. |
| RM-21 | pass | The owner granted “More like this” with two uses left. Revoking it made the next request ask again. |
| RM-22 | skip | No disk quota fixture. |
| RM-23 | skip | Requires a disposable OS. |
| RM-24 | pass | An untrusted approval showed the fingerprint and Windows executable name. Trusting the test device allowed an answer. |
| RM-25 | partial | Tested device trust locally. No second physical device for removal and re-enrollment. |
| RM-26 | partial | Activity and export attributed once, always and deny decisions without request text. Membership transitions untested. |
| RM-27 | pass | The desk agent delivered a direct message to the lap agent through the relay. |
| RM-28 | pass | A cross-machine reply referred to the original sender’s message ID. The two local IDs differed. |
| RM-29 | partial | A second claim returned task.not_open and a conflicting lease returned lease.held. Expiry unmeasured. |
| RM-30 | partial | Down and start preserved agents via the holder. In-place node update excluded. |
| RM-31 | skip | Metrics access needs a separate authorized fixture. |
| RM-32 | pass | Get-AuthenticodeSignature reported NotSigned as expected for this check. Signing requires the person. |
| RM-33 | skip | Requires a disposable OS for the confined Git setup. |
| RM-34 | pass | Holder PID 355344 survived 31 s down with eight agents. The counter advanced from 10 to 42 to 50 with every line from 1 to 70 present. |
| RM-35 | partial | The web file browser marked synthetic .env and id_rsa entries private and showed no contents. TUI untested. |
| RM-36 | skip | No disposable revocation replay setup. |
| RM-37 | skip | Requires a disposable confined environment. |
| RM-38 | skip | Unix only. |
| RM-39 | skip | No isolated login for a confined agent. |
| RM-40 | partial | Doctor reported 89 days left on both certificates. No renewal interval elapsed. |
| RM-41 | skip | No eligible standby for takeover. |
| RM-42 | pass | The preview served a real local web server through the hub and reused its origin. |
| RM-43 | pass | Read two earlier pages above the history anchor and reloaded without losing text. |
| RM-44 | pass | Fake chat showed thinking, tools, plan and stop in order. Queued turns stayed ordered and session options changed mode and effort. |
| RM-45 | skip | Subscription account needs the person. |
| RM-46 | skip | Developer tool excluded by the checklist. |
| RM-47 | partial | ACP agent-9 resumed under the same ID and returned idle after another hello. Transcript continuity unverified. |
| RM-48 | skip | Requires the person’s real program session. |
| RM-49 | partial | Keyboard and palette actions assigned backlog work and refused blocked work. No TUI dispatch. |
| RM-50 | pass | Started a helper using a custom preset backed by the fake agent. |
| RM-51 | partial | Reviewed eight entries including add, delete, rename and edit. Side-by-side view and j/k worked. A 20,000-line file rendered 61 rows. Download unverified. |
| RM-52 | partial | Large diff covered eight changed files without forcing a cutoff. |
| RM-53 | pass | Twice, a 1600×900 window shared with a 900×600 window went from 217×52 to 120×32 cells and back. PowerShell confirmed both cycles. |
| RM-54 | partial | At 360×740 and 390×844 the sampled touch targets measured at least 44 px. Physical phone needs the person. |
| RM-55 | partial | The screen-password browser test passed against a disposable hub. No separate LAN client. |
| RM-56 | skip | Requires the person’s tailnet. |
| RM-57 | skip | Requires a dedicated proxy or tunnel. |
| RM-58 | partial | Four tabs in a grid, divider at 50%, 67% and 63%, maximize, restore and theme sync worked. Firefox, Safari and native 125% and 150% scaling untested. |
| RM-59 | partial | PTY at 80×24 and 148×46 showed Needs you, start list, navigation, attach, detach and quit. No human interaction. |
| RM-60 | skip | Desktop installation excluded. |
| RM-61 | pass | Interrupted agent-9 kept its ID. Restarting Shell agent-7 returned agent.session_missing without --again and started a new conversation with it. |
| RM-62 | partial | Fake chat recorded Always. Checking a real agent’s memory requires the person. |
| RM-63 | pass | Recent Team chat appeared once after each of two reloads. |
| RM-64 | partial | Row 300 survived reload and a second tab. Scrolled back to row 214. Unix raw-terminal probe unavailable. |
| RM-65 | partial | Sampled light and dark screenshots and counts. No exhaustive palette review. |
| RM-66 | pass | Edited a local flow step, ran review and acceptance, returned a failed check once and stopped one task before advancing. |
| RM-67 | partial | Two agents and two reloads preserved one “You” entry in a second tab. At 390 px the window reopened Home, leaving the folder view unverified. |
| RM-68 | pass | Signed remote helper start and a second under the grant both reached idle on the second node. Parent stayed alone. Revoked with four of six uses left. |
| RM-69 | partial | Loopback HTTPS clone showed progress, canceled after reload and cleaned up. A completed clone launched the fixture. Windows locked the store during the extra disk check. |
| RM-70 | skip | Three local IDs yielded a majority of two. Loopback-only addresses produced hub.record_invalid for addresses. No routable voters or persisted record. |
| RM-71 | partial | About checked the default feed and reported no newer version. All three components showed 0.3.79. No download or update. |
| RM-72 | pass | Checked conversation transcript, file input, pane and plain terminal history. |
| RM-73 | pass | Two isolated browser profiles paired and transferred a draft. Paste confirmation and clearing worked. |
| RM-74 | partial | Renamed laptop to Build server without changing its ID. Empty CLI name restored it. Role coverage omitted. |
| RM-75 | pass | After a 107 s wait the supervised test node restarted from PID 611308 to 620972, came back in 1 s and retained its agent. Policy off hid the command. |
| RM-76 | partial | Stand-ins changed Claude 2.1.340 to 2.1.341 and Codex 0.176.0 to 0.177.1. Checked the plan path and history after reload. No real or batch update. |
| RM-77 | partial | Moved a test folder. Noninteractive forget required --yes and removed the missing folder when confirmed. |
| RM-78 | partial | A two-node flow retained accepted Done after hub restart. Also stopped a shared flow. No interruption during a check. |
| RM-79 | partial | A second window showed “A task passed its review.” before and after reload. TUI untested. |
| RM-80 | pass | Signed Mark done and Send to review persisted through restart. The former owner’s report returned task.not_owner. |
| RM-81 | skip | Requires the person’s separate account. |
| RM-82 | pass | Posted to rmcheck before sharing. After acceptance the reader saw one notice with time and channel for t-3. The other project with review off saw none. |
| RM-83 | skip | No short-lived certificate fixture. Normal enrollment had 89 days left. |
| RM-84 | fail | The final folder name was clipped in both themes (t-9065). At minute 31 two markers showed “3 files uncommitted for 31 min · 1 commit not pushed”. With notices off there were no markers through minute 36. Inbox delivery and repeat timing unverified. |
| RM-85 | skip | Requires the person’s dedicated GitHub login. |

## Shared folder reproduction

With two Shell agents in one folder, Changes showed one row with three changed files even after reload.
The 319 px panel gave the final path component (a backslash followed by proj) 16 px for 26 px of text.
Both light and dark themes hid the overflow with an ellipsis. The tooltip retained the full path and machine.
This reproduced twice in the Windows adaptation of `scripts/e2e-changes-shared-folder.mjs`.
The timed check used two separate hubs, each with three uncommitted changes and one unpushed commit.
Both used a 30-minute threshold. One disabled workspace.held_notice.