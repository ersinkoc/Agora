# The install, add-a-machine and add-an-agent guides walked on macOS by a newcomer, 2026-12-09 (roadmap M4.6, t-5281)

An agent session (Claude Code) on the macOS machine followed [Install Agora and open it](../guides/install.md), [Start an
agent](../guides/add-an-agent.md) and [Add a machine](../guides/add-a-machine.md) word for word. It had not written them. The build was
**0.3.63** from `main` at 2bbd5787c (release profile, macOS 27.2 on Apple silicon). The earlier macOS trial is
[2026-12-03](2026-12-03-guides-macos.md); the Linux sibling of this one is t-5256.

How it was run, and where that differs from a person at a Mac:

- **A scratch home for everything.** Every command ran under `env -i HOME=<empty folder> PATH=/usr/bin:/bin:/usr/sbin:/sbin` (after
  the install, with that home's `~/.local/bin` in front, as "open a new terminal" gives), so nothing of the machine's own Agora, shell
  files or PATH was seen. `AGORA_NO_BROWSER=1` made `agora` print its sign-in address instead of opening a browser.
- **A local release, never the real release host.** The release build was served from `https://127.0.0.1:18443` by a small HTTPS
  server with a scratch certificate authority, laid out as a real release (`agora-aarch64-apple-darwin`, its `.sha256` and `.sig`, the
  signed `agora-manifest.json` from `scripts/release-manifest.mjs`). What was pointed there, and nothing else: the installer was fetched
  from that host instead of `raw.githubusercontent.com`; its copy had `base` set to that host and `RELEASE_KEY` set to a scratch test
  key that signed the release (the same change as `scripts/test-install.sh`); `curl` trusted the scratch authority through
  `CURL_CA_BUNDLE` for the installer's two commands only. The signature was checked as for a real release (never `--unsigned`). Agora
  itself reaches the release host only for `agora update`, which was not run.
- **The window was a headless Chrome** (Playwright 1.65.1, Google Chrome, its own profile kept between steps so the browser kept its
  device key). It ignores certificate errors, so the certificate warning of the install guide's step 3 was not seen. The Mac's screen was
  off; the shots stayed in the run's folder and were deleted with it.
- **Questions answered as a person would**, through a pseudo-terminal: `1`, Enter, Enter, `n` for "Start Agora when you log in", and
  `y` to a fingerprint or number only after comparing it with the one the window or the other machine showed.
- **No real coding agent.** The agent was `agora-fake-agent --acp`, added as a manifest (`fake-acp`, "Fake chat agent") in the scratch
  home's `.agora/manifests`; a person would choose Shell or their own agent.
- **One computer.** The new machine of "Add a machine" was a second scratch home on the same Mac, joined by `127.0.0.1:7443` (what
  `agora pair open` says for an Agora that listens on this computer only); a third home tried the window's approval. The run's `agora`
  has no Local Network permission and was never asked for one (all on loopback), so step 1 of "Add a machine" (listening on the network)
  and the search of a bare `agora join` were not tried.

**Time** from an empty home to the fake agent running and shown in the window: **4 min 23 s** of wall clock (install finished 14:50:18,
the agent's tab drawn 14:54:41), most of it the trial looking for where the window shows the browser's fingerprint (below). The
machine's own share: the install 0.7 s, the setup 0.3 s after the last answer, the window's first view 3 s, the trust 0 s, the start
window to the agent's tab 4 s.

**Result:** every step works. The guides were behind the window and the messages in many places (vocabulary changed by t-5195, the
Settings and Agents views redesigned); all fixed with this record. Two product messages pointed to a "This device" heading the window
no longer shows; they now say Settings > Devices and trust (both languages). Four product points went to agent-204 (below); one of them is the window working as designed.

## Install Agora and open it

| Step | What happened | Time | Verdict |
| --- | --- | --- | --- |
| 1. `curl … install.sh \| sh` | "Downloading agora 0.3.63 for aarch64-apple-darwin", "Checksum and release signature verified", "Installed …/.local/bin/agora (Agora 0.3.63)", "Added … to PATH in ~/.zshrc" **and** "… in ~/.profile", the two "Next" lines. No Gatekeeper prompt: a file `curl` writes carries no quarantine flag (only `com.apple.provenance`). | 0.7 s | as written; the guide's sample is Linux's one line, and printed `(agora …)`: **fixed** (macOS gets two lines; `(Agora …)`) |
| 2. `agora` in a Git checkout | The welcome question, `1`, Enter, Enter; "Saved in …/machine.toml.", then **"Starting the Agora service…" and "Starting the local service…"**, "Start Agora when you log in? [Y/n]" (`n`: "Agora will not start by itself when you log in. …"), the sign-in address line, and `agora` returned to the prompt. | 0.3 s | the guide said "Starting the hub…" and "Starting the node…": **fixed** |
| 3. The window | Signed in by that address. Home: "Your machines are ready. Start the first agent.", **Start an agent**, **Add a machine**; the card "Confirm your Agora's address" at the bottom right with **Not now** and **Confirm**; its fingerprint is the one `agora hub fingerprint` prints. The computer is listed on the left under **Machines** with a green dot. | 3 s | the guide said "under **Agents**": **fixed** |
| Every day | `agora status`: the Agora service and the local service, versions, address, "agents running: 0". | | as written |

## Start an agent

| Step | What happened | Verdict |
| --- | --- | --- |
| 1. Start an agent | Machine (this one), Working folder with **Use this folder** and **Browse folders**, **Known folders** "<machine> · proj" with its path, "Create a shared project identity"; Agent and How it acts say "Choose a folder first." | as written |
| 2. The folder, trust | The red text, word for word as the guide quotes it, with `agora node trust --from-hub` and **Copy**. It ended "check that the fingerprint it shows matches "This device", and answer y. Then press Start again": the window has no "This device" any more, and no Start button is shown at that point. The fingerprint is under **Settings** (bottom of the left bar) > **Devices and trust** (group Security) > **Name and fingerprint**. `agora node trust --from-hub` printed "**Your Agora** lists a device this machine does not trust yet. Compare each fingerprint with the one the window shows under "This device":", "Chrome · macOS (web-…) · registered …", the same fingerprint; `y` → "Trusted Chrome · macOS (…) on this machine." | the guide said Settings (gear at the top right) > This device, and quoted "The hub lists…": **fixed**; the two product messages now name Settings > Devices and trust and say "Then choose the folder again" (en, tr) |
| 3. The agent | After choosing the folder again: **Installed**: Fake chat agent (Chat), Shell (Terminal); **Not installed**: Antigravity, Claude Code, Codex, opencode, WrongStack (two), each "not installed" (they are on this Mac, not on the run's short PATH: the guide's first troubleshooting row). "Fake chat agent has nothing to set here." in place of **How it acts**. **Start** → the agent's tab in 4 s: "fake-acp · sky", **Idle**, the machine, `proj`, `main`, the chat ("Nothing said yet. Tell it what to do below."). | as written |
| While it runs | On the left of Home: Projects "proj · 1 agent · <machine>" and Machines "1 agent"; the agent is a card on Home. In **Agents** (left bar) the list is grouped by **Project** (tabs Machine, Project, Agent, State), with the agent's **Actions** (`...`): **Close agent** → "Close fake-acp · sky? Ends this agent. Its conversation stays in the closed list until you remove it." with **Keep it running** and **Close agent**. A right click on the Home card offers Open, Open in new pane, Close agent, Show on board, Show machine. `agora agent start fake-acp --cwd …`, `agent list`, `agent stop` as written. | the guide said "on the left, the agent is listed under its machine" and "`...` beside it on the left": **fixed** |

## Add a machine

| Step | What happened | Verdict |
| --- | --- | --- |
| 1. Listen on the network | Not tried (see above). `agora pair open` said "This **Agora** listens on this computer only (127.0.0.1:7443), …", listed this computer's addresses, and "Another Agora on this same computer can join now: run `agora join 127.0.0.1:7443` there." | quotes said "This hub …" and "The hub will listen …": **fixed** |
| 2. Open for new machines | Terminal: "Your **Agora** is open for new machines for 10 minutes.", "This **Agora**'s fingerprint is 7616 5FC9 …", "Waiting for a machine. Leave with Ctrl+C: …". Window: the main window has no machines icon at the top right, and its **Machines** page has no **Add a machine**; Home has one only before the first agent. **My machines** (with **Add a machine** → **Allow a new machine to join** → "Open for new machines. It closes in 9 min.") opens from Search: **Show my machines**, or **Allow a new machine to join** directly. | quotes and the way to My machines: **fixed**; the missing entry point went to agent-204 |
| 3. Join | `agora join 127.0.0.1:7443`: "Connecting to 127.0.0.1:7443...", "Number 833-275. Approve this machine on your Agora: your Agora shows the same number. Waiting for the owner...". Both homes have this Mac's name, so the Agora asked "A machine named "<name>" has already joined. Replace it? …": answered no, and joined with `--id second-mac` as the guide's troubleshooting row says. | quotes said "the hub": **fixed** |
| 4. Approve | Terminal: "New machine "second-mac" (macos, 127.0.0.1) wants to join. Number 913-583." and the question; a `y` typed the instant it appeared was refused ("That key came too soon after the question to be an answer. Look at both numbers, then answer."); after a look, `y` → "Approved. "second-mac" is joining." and "Your Agora is closed to new machines again.". Window (third home): in **My machines** a line "third-mac wants to join" with **Review and decide** → "A new machine wants to join" (Name, System, Address, Number 834 379), **Deny** / **Numbers match…** → "Do the two numbers match exactly?" **Yes, the numbers match** → joined. The new machine: "Joined. This machine is "second-mac". The certificate authority fingerprint **for your Agora** (SHA-256) is …", "… it connects to **your Agora** by itself.", then the device offer (same fingerprint, `y`). | the guide's "card … **Review**" and quotes: **fixed**; the too-soon guard is now in the guide |
| 5. Start the new machine | `agora`: "Bring agents back …? [Y/n]", "Starting the local service…", "Your Agora's panel is open at http://127.0.0.1:7480/ on this machine. … Sign in with a code from "agora hub login" on your Agora machine …". `agora status` on it: connected as second-mac. In the window: on the left under **Machines** with a green dot; **My machines** shows it **Online** with **Start an agent here**; the main **Machines** page "2 of 2 online". | "appears on the left and in My machines" and "the **+** next to its name": **fixed** |

## Found in the product (sent to agent-204, not changed here)

1. **No way to "Add a machine" from the main window once an agent exists.** Its **Machines** page has no such action and Home's button is
   only in the empty state; **My machines** is reachable only through Search. A newcomer following the old guide looked for "the
   machines icon at the top right", which the main window does not have.
2. **The Machines page labels your Agora's machine "Hub"** (a badge on its card; the other says "Machine"). Not a slip, as agent-204
   answered: Hub, Standby and Machine are the role words the maintainer chose (ADR-0024 Amendment A item 4). The guide now explains
   them where it shows that page.
3. **Two names for one place:** the window's Settings says **Devices and trust**, while several messages said "This device" (the
   heading of the older device page, which the window draws without that heading). The messages are fixed; the heading key
   `settings-group-device` stays for the gallery.
4. **The address card offers `<name>.local:7443` for an Agora that listens on 127.0.0.1 only**, while My machines shows
   "localhost:7443". A machine that later used the confirmed address would not reach it until the Agora listens on the network.

## Not tried

The certificate warning (headless Chrome ignores it), Local Network (loopback only), the search of a bare `agora join`, `agora
--listen`, the login service (`n` was answered), a real agent, and the standby section of "Add a machine".
