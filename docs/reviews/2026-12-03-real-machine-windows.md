# Real-machine run on Windows, 2026-12-03 (roadmap M1.1, t-938)

The Windows run of [the real-machine checklist](real-machine-checklist.md), RM-01 to RM-65, at Agora **0.3.51**, the release installed
on WHITE when the run began. The entries that 0.3.52 touches were run again at **0.3.52** afterwards and are marked so (agent-113's
choice: install and update, enroll and join, agent kinds and doctor, layout files). It was run by an agent session (Claude Code) on
WHITE, which also runs its own Agora node. Every step used disposable homes inside the run folder and its own hub on loopback,
started outside the agent session's kill-on-close job (`Win32_Process.Create`), and stopped only processes the run had started
(checked by process id and command line, and `agora status` naming the run's home before every `agora down`). WHITE's own node, its
holder and its agents were not touched by the checklist steps.

- **Agora:** 0.3.51 (a copy of the installed `agora.exe`, sha256 `8ceb1b68…40f2390`), `agora-fake-agent` built from the `v0.3.51` tag
  (release profile). The 0.3.52 re-runs: the run's copy updated in place by `agora update --version 0.3.52 --release-key
  docs/security/release-key.pub` (sha256 `31ad84ea…`, the published file); the fake agent stayed at v0.3.51.
- **Machine:** WHITE, Windows 11 Pro 10.0.26300; Shells are Windows PowerShell 5.1 (`["powershell.exe", "-NoLogo"]`).
- **Browser:** Chromium 141 (Playwright's build 1194, `--headless=new`) driven over CDP, CSS 1440×900 at 100 %, its own profile (A),
  trusted with `agora node trust <id> <key>` (S4); two more profiles for RM-24, RM-25, RM-36 and RM-53 (B and C). **Terminal client
  and the front door:** `agora tui` and `agora --ui tui` run inside a Shell of the run and driven through the window's terminal (a
  pseudoconsole), as on 2026-11-30.
- **Run folder:** `$RM` = `%TEMP%\agora-rm-20261203T184218` (deleted after the run): run hub on 127.0.0.1:7453 (`machine.toml` written
  by hand with S1's answers: hub and node, ui none, resume ask), S3's `rm-two` (home `$RM\two`, project `$RM\proj2`,
  `COMPUTERNAME=RM-TWO`), RM-06's fresh home, RM-07's `rm-join`, a metrics hub for RM-31. Manifests (S2, the Windows forms): `shell`,
  `rm-screen`, `rm-acp`, `rm-acp-resume`, `rm-acp2` (RM-44), `rm-chat`, `rm-probe`, `rm-helper`, `rm-missing` (RM-19). No confined
  agent was started (#900); no global Git configuration was read or changed.
- **Result:** 36 pass (several in part, said where), 0 fail, 29 skip. No checklist entry failed. One finding outside the entries'
  checks (Activity names a raw command, below), and four smaller observations. One checklist line corrected in this push (the
  approval card's wording); other out-of-date lines are listed at the end for the checklist's owner.

## Results

- **RM-01** **skip**: Linux and macOS only.
- **RM-02** **pass**: the Shell (PowerShell through ConPTY) in `$RM\proj`: `Get-Location` = `$RM\proj`, `"hello" > a2.txt`, `git
  status --short` lists it; it redraws after a resize (RM-53, RM-59); `rm-screen` goes Working, Needs you, Idle (RM-11); `agora agent
  list` answers over the named pipe throughout. Since M2.6 `agora down` keeps the agents ("N agents keep running"); `agora down
  --agents` said "Stopped 8 agents." and none of the holder's 12 child processes (four PowerShell with their conhost, three
  `acp-bridge`, the fake agent) was left, nor any process of the run's home.
- **RM-03** **pass**: Machines: "Your Agora localhost:7453 · machines online 2 of 2", "RM-TWO rm-two Windows · 0.3.51 · heard 1 minute
  ago · Online" and "WHITE white Windows · 0.3.51 · … · Online", each with its agents under it (the system now reads "Windows", #944
  fixed). Typing works in a Shell on each machine.
- **RM-04** **pass**: `rm-two`'s node frozen with `NtSuspendProcess` for 60 s: `agora hub machines` "rm-two · offline, last seen …" at
  18.4 s; online again at the first check after the resume (under 1 s); `agora agent list` there answers.
- **RM-05** **pass** (the 24-hour "old" section: skip, no machine is that old): `hub machines forget rm-two` while online and without a
  terminal: "Nothing was forgotten: this terminal cannot answer. Run it in a terminal, or add --yes."; with `--yes`: "rm-two was not
  forgotten (node.online)". Its node stopped: offline; `forget --old`: "No machine is old: every machine was seen in the last 24
  hours." Machines > RM-TWO > Forget…: "Forget RM-TWO? It and its finished agents leave every window. Its history and usage stay. If it
  connects again, it comes back." with "Also refuse it if it connects again", Keep / Forget → gone from Machines, the start window and
  `hub machines`; its node started again → back, online.
- **RM-06** **pass** (the `agora service` part: skip, WHITE has its own service): an empty home, `agora --ui tui` in `$RM`: the first
  question once; `1`; `n` to other machines; "Bring agents back by themselves after a restart? [Y/n]" `n` → "Agents will not come
  back by themselves after a restart; the window offers to bring each one back. `agora --resume auto --save` turns it on again.";
  "Start Agora when you log in? [Y/n]" `n` (typed; the only Agora task on WHITE is still its own `agora-node`, unchanged); the
  terminal client opened signed in. `status`: hub 0.3.51 on 127.0.0.1:7443 and the node. The node killed after more than a minute:
  back within 40 s, "restarted once in the last 10 minutes; the last crash: exit code -1, less than a minute ago". `agora down` left no
  process of that home. Started from inside an agent, the front door says "The hub could not leave the job of the terminal that
  started it, so it ends when that terminal closes. …" (and the same for the node): right for that place.
- **RM-07** **pass** at **0.3.52** (the LAN parts, the window's answer and the join by an address the certificate does not name:
  skip, the hub listens on loopback): `agora pair open` says the hub listens on this computer only, how to make it listen on the
  network (#943 fixed), that "Another Agora on this same computer can join now: run `agora join 127.0.0.1:7453` there.", and the
  fingerprint. `agora join 127.0.0.1:7453` from a new home: "Number 418-407. Approve this machine on the hub …"; the hub: "New machine
  "rm-join" (windows, 127.0.0.1) wants to join. Number 418-407. … Approve it? [y/N]"; No → "Denied. Nothing was given to that
  machine." / "The owner said no. Nothing was saved."; again with `y` after 2 s: "Approved. "rm-join" is joining." and "Your hub is
  closed to new machines again."; the joiner "Joined. This machine is "rm-join". The hub's certificate authority fingerprint (SHA-256)
  is 16:3C:…", then it offers the hub's devices to trust (a removed device is not among them); `pair status`: "Closed to new
  machines."
- **RM-08** **skip**: needs an SSH target (Linux or macOS).
- **RM-09** **skip**: not built.
- **RM-10** **pass** (0.3.51, and at **0.3.52**): on a second copy, `update --check --release-key …`: "Agora 0.3.51 is the newest
  release." (exit 0); `--version 0.3.50`: "Installing 0.3.50, which is older than this program (0.3.51), because it was asked for by
  name." → 0.3.50; `--version 0.3.51` → back; `agora.exe.old` kept; the machine's own `agora.exe` unchanged; Defender silent. At
  0.3.52: `--check` "Agora 0.3.52 is available (this is 0.3.51). …", `--version 0.3.52` "Updated to Agora 0.3.52. Running agents keep
  going; restart the node to use the new version." (sha256 = the published file); after `agora down` + `agora` the run's hub and node
  were 0.3.52 with all 8 agents kept. (`install.ps1`'s new checks, F2260, were run on WHITE for t-832 in both PowerShells.)
- **RM-11** **pass** (fake agent; real agents need a person): `rm-screen` from the window: Working 1.2 s → Needs you 21.9 s → Idle
  42.6 s, in the full view, the list and on Home; the badge's title "Why is this shown? Read from what is on the agent's screen."
- **RM-12** **pass** (fake ACP agent): a chat, no terminal; `plan`: "Plan · 2 steps · 0 of 2 done" and "Edited a file — edit a.rs"
  (+1 −1); `ask`: "rm-acp · sky wants to run a command · WHITE · run_command · ls · Full request · Deny / Allow" (Allow before opening
  the full request floats "This needs to be read in full before you answer. Review it to decide."), Allow → "Permission given
  run_command", "allowed"; `hello` echoed.
- **RM-13** **pass** (the adapter part; the registry part: skip, none is published): `rm-chat`: `ask` → Allow → "approved"; `cwd` → its
  folder; `crash` after each restart: "The agent stopped unexpectedly. Agora is starting it again (attempt N); …" for N = 1 to 5
  (running again after about 2.5, 4.6, 8.8 and 17.1 s), the sixth: "… again after 5 restarts (last exit code 3), so Agora stopped
  starting it again. Start a new agent to go on."; `agora agent list` `stopped`; header "Ended with an error (exit code 3)"; the input
  is off ("This agent has ended, so it cannot take a request."), also after a reload (#902 fixed).
- **RM-14** **pass**: Browse folders > `$RM\proj` > Use this folder > Shell: "main · The agent will work in this folder. Existing files
  and the current branch are kept."; the Changes panel "WHITE · Shared folder · changes belong to the workspace"; `Get-Location` =
  `$RM\proj` on `main`. With "Create an isolated working copy": `$RM\home\worktrees\shell-1a23ce30a034` on
  `agent/shell-1a23ce30a034`. Close agent on both ("Close shell · amber? Ends this agent. …"): the worktree and its branch stay.
- **RM-15** **pass**: How it acts > Don't ask asks at once "Let the agent act without asking? … Start without asking / Keep asking"
  (Start is off until answered); the probe's arguments end with `--fake-skip-permissions` (not without the option, RM-16); the red bolt
  has no words, its label "Runs without asking: Started so that it acts without asking you first".
- **RM-16** **pass**: "rm-probe will start with Model: m1, Effort: high."; the probe's arguments `… --fake-model m1 --fake-effort
  high`. The helper's card (rm-acp asking for `rm-probe` with model `m1`): "… · Model m1 · … · Only this one can be allowed: a start
  with its own model or effort is always asked."
- **RM-17** **skip**: not built.
- **RM-18** **pass** (the doctor part, 0.3.51 and **0.3.52**; the signed-list install needs a person): "[ok] 53 agent descriptions
  loaded." (55 at 0.3.52, with this run's manifests); `claude`, `codex`, `wstack`, `opencode`, `agy` "is found, installed by you";
  credential notes for claude-code and codex. Settings > Agents was only looked at (nothing installed or updated). 0.3.52's
  `install_dirs` (#1262) could not be isolated here: `wstack` is on this machine's PATH.
- **RM-19** **pass** (0.3.51, the CLI again at **0.3.52**): `rm-missing` (`launch = ["rm-no-such-program"]`): the start window lists it
  under "Not installed", and picked: "This machine cannot find rm-no-such-program in its PATH. Install it there, or start Agora on that
  machine from a terminal where rm-no-such-program runs."; Settings > Agents "rm-missing · Not installed", its card the same reason;
  `agora agent start`: "Error agent.program_missing: rm-missing did not start: this machine cannot find rm-no-such-program in its
  PATH. …" (#903 fixed); the terminal client's start list ends with "Not found on this machine: rm-missing (`rm-no-such-program`). The
  machine cannot find their programs in its PATH. …".
- **RM-20** **pass** (the 10-minute rule and "Stop it" not reached): the run's node and holder killed: the supervisor started the node
  again with 0 agents; `agora agent list` `interrupted` with `resume` or `start-again`; the Agents list shows them under "Stopped" with
  Resume or Start again; Resume on `rm-acp` brought the same agent back in its folder. `agora down`, the holder ended, then `agora
  --resume auto`: the three resumable agents came back by themselves, the start-again kinds stayed interrupted, and `machine.toml`
  kept `resume = "ask"`.
- **RM-21** **pass**: `mcp agent_start {"kind":"rm-screen","prompt":"hello"}` from `rm-acp`: "rm-acp · sky asks to start a rm-screen
  agent" with the folder and "Its first prompt"; Review: "Only this one can be allowed: this kind runs any program it is given, so it
  is never started without asking."; Allow → the helper, nested under its parent. Deny → nothing starts, and the agent is told
  (`mesh.start_denied`; checked with S5 as the agent, since the fake agent stops waiting after 3 s). `rm-helper`: "What to allow ·
  Only this one · More like this · Up to 3 rm-helper agents in this folder while rm-acp · sky runs, without asking again"; More like
  this + Allow, then the next start with no card (0.6 s); the parent's pane "Can still start 1 rm-helper without asking in …\proj ·
  Revoke"; after Revoke the next start asks again.
- **RM-22** **skip**: not built.
- **RM-23** **skip**: only in a disposable OS account or VM (#900).
- **RM-24** **pass**: browser B, trusted on WHITE only: the start window on RM-TWO says "RM-TWO has to trust this browser once before it
  starts agents from it, so that the hub alone can never run programs there. …" with `.\agora.exe node trust --from-hub` and Copy;
  after the trust, `rm-chat` started on RM-TWO and its Allow worked; Activity lists "Started an agent in a folder" and "Answered an
  approval". Settings > This device said "Trusted on 1 machine"; the per-machine wording "does not trust this browser yet" is under
  Settings > Machines (seen in RM-25).
- **RM-25** **pass**: browser C: Ask another device to approve → "Asked. … Its fingerprint must read 7552-bb59-9ef5-5c86-0d05-b16b."; in
  A "Chrome · Windows · eff4 asks to be trusted" with the same fingerprint, "On these machines RM-TWO WHITE · All of them, and any
  machine that trusts this device later." → Approve: C "trusts this browser" on both and starts a Shell with no command typed. Your
  other devices > Remove ("Your machines will no longer accept answers from it. This cannot be undone here.") → C "does not trust
  this browser yet" on both, and its start is refused.
- **RM-26** **skip**: needs a second person.
- **RM-27** **pass**: S5 from a Shell on WHITE to `rm-two/agent-1`: it arrives once, `provenance.node` "white"; Team chat lists it once,
  "between machines". To the stopped `rm-two`: `delivery_failed` "node.offline" with the original `reply_to`, 2.0 s after the send.
- **RM-28** **skip**: not built.
- **RM-29** **pass**: S5 as an agent on each machine: one claim wins, the other gets `task.not_open`; one lease, the other
  `lease.held` naming the holder and its end time; with `rm-two`'s node stopped a task created on WHITE stays on the hub, and the
  returning `rm-two` lists every task. (`rm-two` was a bare `node run`, which takes no role lock and so gets no holder: its Shell ended
  with the node, as the safety rules say.)
- **RM-30** **skip**: Linux and macOS. On Windows the 0.3.52 update above kept every agent through the node restart.
- **RM-31** **pass**: a hub with `--metrics`; `metrics-token create rm` ("It is shown only now. It can read `/api/metrics` and nothing
  else …"); `/api/metrics` with it: Prometheus text, 200; `/api/audit` with it: 401; after `revoke rm`: 401.
- **RM-32** **skip**: needs the signing account (ADR-0077); `Get-AuthenticodeSignature` on the published 0.3.51 program says
  NotSigned, as expected today.
- **RM-33** **skip**: only in a disposable OS account or VM (#900).
- **RM-34** **pass** (the window; the terminal client's view not checked: the counter Shell ended in RM-20 before it ran): a PowerShell
  counter in a Shell; `agora down`: "9 agents keep running"; `status` counts them with the node down; 30 s; `agora`: the same holder
  and PowerShell processes, the Shell shown running with its terminal (not "Finished", #907), still counting, no gap.
- **RM-35** **pass**: `.env` and `id_rsa` in `$RM\proj`: Files lists them as ".env, kept private" (title "Kept private: it may hold a
  secret", they cannot be opened); Changes: "Changed, content hidden" with "Kept private: it may hold a secret"; the File manager lists
  them, and with one selected Download is off; the terminal client: `o` marks them "private", `r` shows "Changed, content hidden (+1
  -0). Kept private: it may hold a secret". Their content never appeared.
- **RM-36** **pass**: after C's Remove, `agora node trust <C's id> <key>` on WHITE (`--from-hub` does not offer the removed device:
  "Every device registered on the hub is already trusted on this machine."); after `agora down` + `agora`, C's Settings shows WHITE
  "trusts this browser".
- **RM-37** **skip**: only in a disposable OS account or VM (#900).
- **RM-38** **skip**: only in a disposable OS account or VM (#900).
- **RM-39** **skip**: not run in this session (Windows pass on 2026-11-21).
- **RM-40** **pass** (the days left; a renewal needs 60 more days): doctor "This machine's hub certificate is valid for 89 more days. It
  renews itself when a third of its life is left, …" and "The hub's own certificate is valid for 89 more days. The hub replaces it by
  itself when 30 days are left, without a restart."; `rm-two` the same, 89 days.
- **RM-41** **skip**: not built.
- **RM-42** **skip**: not built (schema only).
- **RM-43** **skip**: not built.
- **RM-44** **pass** (#908 fixed): `rm-acp2` (`--config-options --bypass-mode`): `rich` "Thought" and the tool call with its path;
  `plan` "Plan · 2 steps · 0 of 2 done"; during `slow` two prompts show "Waiting" and "Sent when this turn ends"; Stop turn: the
  "sleep" call reads "Stopped" (no spinner), the composer note goes once Idle, and "queued one" then "queued two" each sit above its own
  answer. Mode lists "Default | Turbo (does not ask) | Plan"; Turbo opens "Let rm-acp2 · violet act without asking?" at once, Mode
  reads "Waiting for your approval" ("Answer the request to switch. Nothing has changed yet."); Review: "… Setting Approvals · Switch
  to Turbo · This covers this agent's session only. · Deny / Allow"; after Allow the bolt says "… Because of: Mode: Turbo".
- **RM-45** **skip**: needs a person (plan limits of subscription agents).
- **RM-46** **skip**: nothing to check in the release.
- **RM-47** **pass** (the window; the terminal client's tab showed it Idle with "mode Build · model Fake 1"): `rm-acp`: `hello`;
  `agora down`; `agora`: the same agent and session, not under "Stopped", Mode Build and "Asks less" kept; `hello again` answered.
  The earlier turns are shown again (the chat history now survives a restart; the entry's "See" line predates that).
- **RM-48** **skip**: not built.
- **RM-49** **skip**: not run in this session (part A passed on Windows 2026-11-21; the paste probe is not in the repository).
- **RM-50** **skip**: not built.
- **RM-51** **pass**: a change, an addition, a deletion and a rename (`git mv`): "7 files +6 −2"; Show All 7 / Changed 1 / Added 4 /
  Deleted 1 / Renamed 1 ("c2.txt was c.txt"); M/A/D/R; removed lines red with `−`, added green with `+`, in Unified and Side by side;
  Wrap lines (in Unified); `j` to the next file. Files: "Changed since the last commit" and "Added since the last commit"; "Filter files
  by name", "Find in the file", "Copy the whole file". The File manager (Ctrl K > "Open the File manager beside"): Download gave the
  45-byte file.
- **RM-52** **skip**: not built.
- **RM-53** **pass**: the same Shell in B at 900×560 and A at 1440×900: `$Host.UI.RawUI.WindowSize` 120×29 (B's); B left the Shell:
  195×52.
- **RM-54** **skip**: needs a real phone.
- **RM-55** **pass** (the remote sign-in with the password: skip, the hub listens on loopback; listening on all addresses brings the
  Windows Firewall question, which is the person's): `agora password set` in a terminal (from a pipe: "Setting the screen password
  needs an interactive terminal: …", exit 2); it signed the windows out; a window at `localhost` signs in with the code alone; Lock
  signs the window out while the agents keep running; Settings > Screen password > Change password: "Saved. Every other window was
  signed out."; `agora password clear`: "Screen password removed. A sign-in code alone is enough again. 1 open session was signed out."
- **RM-56** **skip**: needs a tailnet.
- **RM-57** **skip**: needs a real tunnel.
- **RM-58** **pass** at **0.3.52** (Chrome at 100 % only; "Customize a colour"'s refusal not tried): Save layout as "rm58" with three
  panes, reload: kept; Saved layouts… "rm58 · Use · Rename · Delete" > Use; Reset layout; More > Export (1697 bytes) and Import… of it;
  a 277 239-byte file: "This file is too large to be a layout (at most 256 KB)." with Import off (0.3.52's cap); Dark, Light and
  System switch at once; Edit theme: "All text and controls are easy to see (WCAG AA)."
- **RM-59** **pass** (in part): `agora tui` in a pseudoconsole: agents by kind and colour (two Shells of one name told apart, "shell ·
  rose 2"); `s` lists every installed kind over 5 pages (#910 fixed); an `rm-chat` request: "Needs you" on its row and "1 need you",
  answered with `y` in the list; Ctrl-] back to the list; at 81×23 the reader redraws to fit. The terminal client is a device of its
  own: before trust it says "This device is not trusted by that machine yet …" with the command and the fingerprint, which `agora node
  trust --from-hub` showed the same. Not done: Alt+Y in the agent's tab (Alt keys typed through the window's terminal reach the program
  as ESC and the letter apart, so the letter lands in the draft; sent as one piece Alt+A worked, see RM-62: a limit of this way of
  driving it, not judged). Not seen: "<agent> is waiting for you" and "N waiting" (both strings are in `tui.ftl`).
- **RM-60** **skip**: the desktop app is t-936's run on Windows.
- **RM-61** **pass**: `rm-acp-resume` and a Shell through the holder; the run's node and holder killed; `agora agent list`: `agent-1
  rm-acp-resume idle interrupted resume`, `agent-2 shell unknown interrupted start-again`; `resume agent-1`: "Resumed agent agent-1 in
  …\proj"; `resume agent-2`: "Error agent.session_missing: agent-2 cannot continue its own session. Start it again instead." (exit 1);
  with `--again`: "Started agent agent-2 again in …\proj (a new conversation)".
- **RM-62** **pass** (the fake-agent part): `ask-kinds allow_always,allow_once`: the card shows Allow always beside Allow and Deny, with
  "rm-acp · sky remembers this answer and will not ask again for what it counts as the same request. It decides what that covers and
  how long it keeps it, …"; Allow always → "selected:allow_always" and "Asks less". In `agora tui`: "Alt+Y allows it, Alt+A allow always
  (asks first; the agent remembers it), Alt+N denies it"; Alt+A → "y allows it · A allows it always (the agent remembers it) · n
  denies it · …"; `A` → "selected:allow_always", "[asks less]".
- **RM-63** **pass**: S5 from a Shell to `#rm` (`delivered_to` 8): Team chat shows "[#rm] RM-63 hello" (the project is shared with
  `rm-two`), after a reload, in a second tab, and in the first tab once it reconnected after `agora down` + `agora`, with no new
  message.
- **RM-64** **skip**: not run in this session (Windows pass on 2026-11-30 at 0.3.47).
- **RM-65** **skip**: not run in this session (Windows pass on 2026-11-30 at 0.3.47).

## Finding and observations

- **Activity names a raw command** (sent to agent-113): Activity (`#/audit`) lists "PreviewList | white | Done" and "PreviewList |
  rm-two | Done", a pair every few seconds while a window is open. `locales/en/web.ftl` has no `audit-action-previewlist` on main, so the
  window shows the command's name, and the rows crowd out the actions a person made.
- The mode-switch card shows each value with its raw id beside it: "Setting Approvals approvals", "Switch to Turbo turbo" (RM-44).
- The window gave two Shells in one project the same name, "shell · rose" (one started from the window, one from `agora agent
  start`); the terminal client tells them apart ("shell · rose 2").
- An agent stopped with its machine reads "Finished" beside its Resume or Start again button in the Agents list (RM-20).
- Before trust, Activity records the refused folder choice with the raw code as its outcome: "Selected a folder | rm-two |
  approval.signature_invalid" (RM-24).

## Checklist lines out of date (0.3.51)

- Common setup and RM-12: an approval card says "<agent> wants to run a command" (or "wants to start another agent"), not "… asks
  permission". Corrected in this push.
- RM-20: the Agents list's group is "Stopped"; "Stopped when the machine shut down" is not shown there.
- RM-47: the earlier turns are shown again after a restart.
- RM-59: the list says "Needs you" on the row and "N need you" in the footer.
