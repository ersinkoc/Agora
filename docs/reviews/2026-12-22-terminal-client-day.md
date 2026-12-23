# A day in the terminal client on macOS, 2026-12-22

t-13498, F518710–F518729. Apple silicon, macOS 27.2.1, base `7979a7389`. The client ran in real PTYs with
separate temporary homes, a loopback hub, two nodes, small Git repositories and scripted terminal and
ACP runs of `agora-fake-agent`. Chrome ran headless with a disposable profile. No personal account or
running project was used. “Fixed” below means verified in a private build before release, pending push.

| Action | Seen | Verdict |
| --- | --- | --- |
| Sign in on the hub machine and elsewhere | Local login opened the list. A fresh code and the fixture CA opened a second client in Turkish. | Pass |
| Compare the window and list | Both showed three running agents on two machines, the same kind and accent names and Idle. A fourth, finished agent did not count as running. | Pass |
| Distinguish devices | Two terminal sessions were labelled “A browser”. New logins show “Terminal client, macOS” in light and dark. Older rows keep their original summary. | Fixed |
| Enter a terminal and switch agents | Enter showed the script for the selected machine. Ctrl-] and F12 returned to the list. A second agent opened a second tab. | Pass |
| Type and paste | Echo showed Turkish text, 桜 and an emoji from a bracketed paste. Both clients followed the same conversation. | Pass |
| Scroll and search | Wheel events moved into earlier numbered lines and back. Ctrl+K and Alt+K opened commands. Filtering found splits while tiled. The board filter found a title. No text-search key was advertised inside the live terminal. | Pass |
| Layout | Exercised 1 through 6, h/l, z, split in each direction, swap, move to next, width and height changes, reset, details and mouse capture. | Pass |
| Resize | 125×34 to 80×24, 18×5 and 3×2 and back. The tiny views clipped text. The same client recovered at full size. | Pass, limited at tiny sizes |
| Files and changes | Opened fruit.txt, read both lines, returned to the folder and compared the added Şeftali 桜 line in the one-file diff. | Pass |
| Start, stop and remove | Started a Demo from the numbered list, stopped it with confirmation and saw Finished. Removing a running agent said to stop it first. Resume and restart on a running agent explained the prerequisite. | Pass |
| Close a finished tab | w said the stopped agent kept running. The patched footer only gives that assurance for a running agent on an online machine. | Fixed |
| Chat, requests and notices | The fake chat agent echoed a Unicode prompt. Its request changed the count to one. An untrusted device got setup instructions. After fixture trust, Alt+Y and Alt+N yielded allowed and denied. | Pass |
| Reply after another client | Paused the second client with SIGSTOP, answered on the first, queued the late answer and resumed with SIGCONT. The raw protocol error became the first decision and a statement that nothing changed. Tested both decisions in Turkish and the unknown outcome in a unit test. | Fixed |
| Device and agent actions | Inspected helper permissions, device request and approval screens, typing grant, pairing, reply and address actions. Folder start showed the trust prerequisite. No real device was paired or external address opened. | Entry and refusal paths only |
| Board on one machine | A task created by the fake agent was visible. Details said it was missing. Add was offered but unavailable. Separate case t-13517, F518815–F518819. | Open |
| Board on a shared project | Enrolling a second node with the same Git root promoted the card. Details and history opened. Created another card with title, description, priority and label, filtered by title, and opened its details. Fixture claim and completion moved it to Done. | Pass |
| Team chat, map and tasks | A saved four-pane layout showed the fixture project message, map, usage and board. Opened and cancelled Message everyone. Grouping and board settings opened. | Pass |
| Hub away and back | The footer said it was retrying. On return it warned of possible typing loss. Blind input did not appear on the terminal. The dedicated lost-link test checked bytes including paste. | Pass |
| Node away and back | Counts changed from 2/2 to 1/2 and back. The agent was marked away, then interrupted after its node returned. | Pass |
| Sign out from the window | The original terminal retried for over a minute. A confirmed 401 now ends the login with instructions. Tested both local and remote exits and a separate outage. | Fixed |
| Quit, restart, terminate | q and SIGTERM restored termios, cursor and alternate screen. Restart recovered tabs. SIGKILL cannot run cleanup. A panic-unwind test covers the reset path. | Pass, except uncatchable kill |
| Close the terminal itself | With stdout and stderr attached to the same drained PTY, closing the master gave exit 101 in 4/4 runs. An extra cursor write failed after reset. Fixed build exited 0 in 4/4 runs and emitted no diagnostic with stderr piped. | Fixed |
| Keyboard and colour | Replayed CSI and SS3 arrows, F12 (1b 5b 32 34 7e), Ctrl-], escape-prefixed Alt and bracketed paste. Checked local xterm-color and xterm-256color terminfo. Turkish NO_COLOR showed state words. Selected Dark and Light. | PTY coverage only |

The key bytes were sent directly. No capture from a live Terminal.app or iTerm2 profile was available.
The tests do not establish how custom Option-key mappings, system clipboard integrations, physical sleep,
or a live service respond. The built-in ignored measurement tests were left alone.

Checks included 1,771 hub, 118 protocol and 706 terminal library tests, 587 binary unit tests,
the local sign-out and lost-link integration tests, the related CLI checks, all-target Clippy and formatting.
The web build passed along with 6,772 web tests and 190 reachable entries, including the sessions card.
