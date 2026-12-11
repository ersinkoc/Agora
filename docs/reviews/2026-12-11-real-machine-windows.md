# Real-machine run on Windows, 2026-12-11 (roadmap M1.1, t-6178)

The Windows run of [the real-machine checklist](real-machine-checklist.md) at Agora **0.3.67**, by an agent session (Claude Code) on
WHITE, which also runs its own Agora node. Every step used a disposable run folder with its own hub on loopback, started outside the
agent session's kill-on-close job (`Win32_Process.Create`), and stopped only processes the run had started (checked by process id and
command line, and `agora status` naming the run's home before every `agora down`). WHITE's own node, its holder and its 11 agents were not
touched by any step (the same node process before and after). No real input was used on WHITE: the browser steps ran in headless
Chromium.

- **Agora:** 0.3.67, a copy of the installed `agora.exe` (sha256 `48ab5a42…20fae7a`, the published
  `agora-x86_64-pc-windows-msvc.exe`); `agora-fake-agent` built from the `v0.3.67` tag (`a2f802fbf`, release profile).
- **Machine:** WHITE, Windows 11 Pro 10.0.26300; the run's Shell manifest is Windows PowerShell 5.1 (`["powershell.exe", "-NoLogo"]`).
- **Browser:** Chromium 141 (Playwright's build 1194, `--headless=new`) over CDP, CSS 1440×900 at 100 %, its own profile (A); two more
  profiles for RM-24, RM-25, RM-36 and RM-53 (B and C). The terminal client ran inside a run Shell, driven through the window's terminal.
- **Run folder:** `$RM` = `%TEMP%\agora-rm-20261211T161138` (deleted after the run): run hub on 127.0.0.1:7453 (`machine.toml` written by
  hand with S1's answers: hub and node, ui none, resume ask), S3's `rm-two` (home `$RM\two`, project `$RM\proj2`,
  `COMPUTERNAME=RM-TWO`), RM-06's fresh home, RM-07's two joiners, a metrics hub for RM-31. Manifests (S2, the Windows forms): `shell`,
  `rm-screen`, `rm-acp`, `rm-acp-resume`, `rm-acp2` (RM-44), `rm-chat`, `rm-probe`, `rm-helper`, `rm-missing` (RM-19). No confined agent
  was started (#900); no global Git configuration was read or changed.
- **Result:** of the 73 rows, 33 pass, 7 pass in part (said where), 0 fail, 33 skip (RM-66 to RM-73, added during this run, were not
  run). One finding (RM-21: the helper permission cannot be revoked from the window), two checklist steps out of date (S5 and the
  Home-based steps), and the smaller observations below. RM-66 to RM-73, the PowerShell 7 Shell and Rename… on a machine card were run
  at **0.3.68** on 2026-12-12 ([below](#follow-up-at-0368-2026-12-12)).

## Setup

- S0 pass: $RM under %TEMP%; proj git init (test identity on the one commit).
- S1 pass (machine.toml by hand, as 2026-12-03: hub+node, ui none, 127.0.0.1:7453, names localhost, resume ask; started with Win32_Process.Create
  from $RM): "Starting the Agora service… / Starting the local service… / Agora is running on this machine. …"; status: hub 0.3.67 on
  127.0.0.1:7453, node "connected to wss://localhost:7453 as white". (Wording since 0.3.51: "the Agora service", "the local service".)
- S2 pass: 7 manifests; doctor "[ok] 54 agent descriptions loaded.", each rm-* and shell "is found, installed by you".
- S3 pass: proj2 cloned (origin removed); `hub code` → "Enrollment code: XXXX-XXXX (valid for 10 minutes). …"; `node enroll --id rm-two`
  (COMPUTERNAME=RM-TWO): "This machine is enrolled as rm-two. …", then it lists browser A with its fingerprint and, without a terminal,
  "Nothing was trusted: … pass --yes with --fingerprint"; `node trust --from-hub --yes --fingerprint 5552-…` → trusted; `node run --project
  $RM\proj2` started outside the job; `hub machines`: "rm-two · online", "white · online".
- S4 pass: Settings > Devices and trust shows "Not trusted yet", fingerprint 5552-230b-…-27a2 and the node-trust command line;
  run → "Device web-94a07edfa7f60baa can now answer requests for your OK on this machine."

## Results

- RM-02 pass (the "agora down --agents" part at clean-up, below): the Shell (the run's manifest: PowerShell through ConPTY, the user's
  profile prompt) in `$RM\proj`: `Get-Location` = `$RM\proj`, `"hello" > a2.txt`, `git status --short` lists `?? a2.txt`; header "shell ·
  violet 1 · Idle · WHITE · proj · main". `agora agent list` answers over the named pipe. The holder is up: `agora hold --home $RM\home`.
  (rm-two, which has no manifests folder, runs the built-in Windows Shell: cmd.exe.)
- RM-03 pass: Machines: "Your Agora localhost:7453 · machines online 2 of 2 · agents running 2", "RM-TWO rm-two Windows · 0.3.67 · heard 12
  seconds ago · Online" with its Shell under it, and WHITE; typing works in a Shell on each machine (`echo rm03-two` on RM-TWO, the RM-02
  commands on WHITE). The Machines page now also shows each machine's CPU, memory and drives, and "Agora on this machine 7.2 MB · 1
  terminal open".
- RM-04 pass: rm-two's node frozen with NtSuspendProcess for 60 s: `hub machines` "rm-two · offline, last seen 2026-12-11 14:18 UTC" at 21.1 s;
  "online" again 0.7 s after the resume, by itself; `agora agent list` there answers (its Shell running).
- RM-05 pass (the 24-hour "old" part: skip, no machine is that old): `hub machines forget rm-two` while online with no terminal:
  "Nothing was forgotten: this terminal cannot answer. Run it in a terminal, or add --yes."; with `--yes`: "rm-two was not forgotten
  (node.online)". Its node stopped: "rm-two · offline, last seen …"; `forget --old`: "No machine is old: every machine was seen in the last
  24 hours." Machines > RM-TWO (Offline, "One agent was running · They keep going on RM-TWO …") > Forget…: "Forget RM-TWO? It and its
  finished agents leave every window. Its history and usage stay. If it connects again, it comes back." with "Also refuse it if it
  connects again · It would need a new join code." and Keep / "Forget RM-TWO" → gone from Machines, from the start window and from
  `hub machines`; its node started again → back, "rm-two · online".
- RM-06 pass (the `agora service` part: skip, WHITE has its own login task): an empty home, `agora --ui tui` in `$RM` from a run Shell:
  "Welcome to Agora. What should this machine do? 1) Start Agora here … 2) Just this machine, alone 3) Join an Agora that runs on another
  machine"; `1`; "Let other machines of yours connect? [y/N]" `n`; "Bring agents back by themselves after a restart? [Y/n]" `n`; "Saved in
  …\fresh\machine.toml."; then, started from inside the Shell's job: "The Agora service could not leave the job of the terminal that started
  it, so it ends when that terminal closes. …" (and the same for the local service), right for that place; "Start Agora when you log
  in? [Y/n]" `n` (typed; the only Agora task on WHITE is still its own `\agora-node`); the terminal client opened signed in ("Pick up where
  you left off … s Start an agent … 1/1 machine · 0 agents · 0 need you"). `status`: hub 0.3.67 on 127.0.0.1:7443 and the node. The node
  killed: running again about 30 s later, `status` "restarted once in the last 10 minutes; the last crash: exit code -1, less than a minute
  ago". `agora down` left no process of that home.
- RM-07 pass (the LAN parts and a join by an address the certificate does not name: skip, the hub listens on loopback): `agora pair open`
  says "Your Agora is open for new machines for 10 minutes.", that it listens on this computer only and how to make it listen on the
  network (it lists the computer's addresses and warns about `0.0.0.0`), "Another Agora on this same computer can join now: run `agora join
  127.0.0.1:7453` there. …", and the fingerprint. `agora join 127.0.0.1:7453` from a new home: "Number 365-285. Approve this machine on your
  Agora: your Agora shows the same number. Waiting for the owner..."; the hub: "New machine "rm-join" (windows, 127.0.0.1) wants to join.
  Number 365-285. Is it the same number on that machine? Approve it? [y/N]"; n → "Denied. Nothing was given to that machine." / "The owner
  said no. Nothing was saved."; again, y → "Approved. "rm-join" is joining." and "Your Agora is closed to new machines again. …"; the joiner
  "Joined. This machine is "rm-join". The certificate authority fingerprint for your Agora (SHA-256) is 81:B4:…", then it offers the
  hub's devices to trust ([y/N], n → "Nothing was trusted."); `pair status`: "Closed to new machines. …". **The window's answer:** a second
  joiner (`rm-join2`): Home > Needs you "rm-join2 wants to join · Compare its number … · Review and decide", and the open state "Open for new
  machines. It closes in 9 min."; Review: "A new machine wants to join · Name rm-join2 · System Windows · Address 127.0.0.1 · Runs out in 4
  min · Number 852 346 · … · Deny / Numbers match…" > "Do the two numbers match exactly? · Go back / Yes, the numbers match" → the joiner
  "Joined. This machine is "rm-join2". …".
- RM-08 skip: needs an SSH target (Linux or macOS).
- RM-09 skip: not built.
- RM-10 pass: a second copy `$RM\upd\agora.exe`. `update --check --release-key <v0.3.67 tag's key>`: "Agora 0.3.67 is the newest release." (exit 0);
  `--version 0.3.66`: "Installing 0.3.66, which is older than this program (0.3.67), because it was asked for by name." / "Updated to
  Agora 0.3.66. Running agents keep going; restart the local service to use the new version." → `--version` 0.3.66; `--version 0.3.67` →
  0.3.67, sha256 = the published file; `agora.exe.old` kept; the installed `agora.exe` unchanged.
- RM-11 pass (fake agent; real agents need a person): `rm-screen` from the window (Ctrl K > Start an agent, the run's proj): `agora agent
  list` and the window's badge: working 1.1 s → blocked ("Needs you") 21.7 s → idle 42.3 s; the badge's title "Why is this shown? Read
  from what is on the agent's screen."; Home lists "rm-screen · slate #3 · Idle · WHITE · proj". (The window has no "Start an agent" button on
  Home any more; the start window opens from Ctrl K, a project's actions or a machine.)
- RM-12 pass (fake ACP agent): a chat, no terminal; `plan`: "Plan · 2 steps · 0 of 2 done · read the code · fix the bug" and "Edited a
  file · Edited a.rs" with its hunk (+1 −1); `ask`: "Asked for permission run_command · Show the request" in the chat and the card "rm-acp ·
  sky wants to run a command · WHITE · asked 0 sec ago · 10 min left · run_command · ls · Full request · Deny / Allow"; the floating card
  first: "This needs to be read in full before you answer. Review it to decide." (Later / Review); Review opens Needs you > "rm-acp · sky
  wants to run a command · WHITE · proj · asked 2 min ago · 9 min left" with the full request; Allow → "Permission given run_command",
  "allowed"; `hello` echoed; Idle.
- RM-13 pass (the adapter part; the registry part: skip, none is published): `rm-chat`: `ask` → the floating card "rm-chat · amber wants
  to run a command · WHITE · run_command · ls · Later / Deny / Allow" → Allow → "Permission given run_command", "approved"; `cwd` → its
  folder (`$RM\proj`, cwd and session_cwd); `crash` after each restart: "The agent stopped unexpectedly. Agora is starting it again
  (attempt N); the conversation goes on where it can." for N = 1 to 5 (running again 2.6, 4.2, 8.4 and 16.4 s after crashes 2 to 5), the
  sixth: "The agent stopped unexpectedly again after 5 restarts (last exit code 3), so Agora stopped starting it again. Start a new agent
  to go on."; `agora agent list` `stopped`; header "Ended with an error (exit code 3)"; the input is off ("This agent has ended, so it
  cannot take a request."), also after a reload.
- RM-14 pass (one line of the entry not seen, below): the start window on WHITE offers the known folder `$RM\proj` with "main · The agent will
  work in this folder. Existing files and the current branch are kept." > Shell: header "shell · teal · Idle · WHITE · proj · main",
  `Get-Location` = `$RM\proj` on `main`. With "Create an isolated working copy" the line reads "main · The agent will work in an isolated copy
  of this folder, on a branch of its own. This folder and its branch are not changed."; the Shell works in
  `$RM\home\worktrees\shell-1a2658aed557` on `agent/shell-1a2658aed557` (header shows that branch). Close agent on both ("Close shell · teal?
  Ends this agent. Its conversation stays in the closed list until you remove it. · Keep it running / Close agent"): both `done stopped`;
  the worktree and its branch stay. **Not seen:** the entry's "shared-folder icon beside the branch, tooltip "Shared folder · changes
  belong to the workspace"": the agent's header has no such icon, title or tooltip at 0.3.67 (no "Shared folder" in its page); the
  Changes panel says "proj · main · WHITE · Shared folder · …\proj · 1 file changed".
- RM-15 pass: `rm-probe` > How it acts > Don't ask asks at once "Let the agent act without asking? With "Don't ask" chosen, the agent runs
  commands and changes files without asking you first, for as long as it runs. · Start without asking / Keep asking" (Start is off until
  answered; then "This agent will act without asking you."); the probe's arguments end with `--fake-skip-permissions` (not without the
  option, RM-16); the bolt's label "Runs without asking: Started so that it acts without asking you first".
- RM-16 pass (the helper card's settings line: see RM-21): "rm-probe will start with Model: m1, Effort: high."; the probe's arguments
  `… --fake-model m1 --fake-effort high`, without `--fake-skip-permissions`.
- RM-17 skip: not built.
- RM-18 pass (the doctor part; the signed-list install needs a person): "[ok] 54 agent descriptions loaded."; antigravity, antigravity-acp,
  claude-code, codex, opencode-acp, wrongstack, wrongstack-acp "is found, installed by you"; "[ok] 40 agents of the ACP registry are known
  here, untested in Agora; 26 of them find their program on this machine. …"; the credential notes for claude-code and codex. Nothing
  installed or updated.
- RM-19 pass: `rm-missing` (`launch = ["rm-no-such-program"]`): `agora agent start`: "Error agent.program_missing: rm-missing did not start:
  this machine cannot find rm-no-such-program in its PATH. Install it there, or start Agora on that machine from a terminal where
  rm-no-such-program runs."; the start window lists it under "Not installed" ("rm-missing · Terminal · not installed"), and picked shows
  the same sentence; Settings > Agents > WHITE > "Not installed on this machine. Install the program there and it can start; nothing here
  runs or downloads anything." > its card: "Id rm-missing · Runs in a terminal · This machine cannot find rm-no-such-program in its PATH.";
  `agora tui`'s start list on white (5 pages) ends each page with "Not found on this machine: rm-missing (`rm-no-such-program`). The
  machine cannot find their programs in its PATH. …".
- RM-20 pass (the 10-minute rule and "Stop it" not reached): `rm-acp`, `rm-acp2`, `rm-acp-resume`, Shells, probes and helpers running;
  the run's supervisor, node and holder ended with `Stop-Process -Force` (process ids from the run's `agora status` and `run/hold.pid`, each
  checked to name the run's folder); `agora --ui none --resume ask`: the node up with 0 agents; `agora agent list` `interrupted` with
  `resume` (rm-acp, rm-acp2, rm-acp-resume) or `start-again` (Shells, probes, helpers); the Agents list shows them under "Stopped" ("Stopped
  with its machine") with Resume or Start again; Resume on `rm-acp` from the window brought the same agent back in its folder (Idle). Then
  `agora down` ("3 agents keep running") and `agora --resume auto`: `rm-acp2` came back by itself, the start-again kinds stayed
  interrupted, and `machine.toml` kept `resume = "ask"`.
- RM-21 pass in part (**the Revoke step not reached**, finding below): `mcp agent_start {"kind":"rm-screen","prompt":"hello"}` sent as a
  prompt to `rm-acp`: inline "rm-acp · sky asks to start a rm-screen agent · WHITE · asked 0 sec ago · 10 min left · $RM\proj · hello · Deny
  / Review", then the floating "rm-acp · sky wants to start another agent · Review shows its folder, prompt and settings in full before you
  answer. · Later / Review"; Review: "rm-acp · sky on WHITE asks to start a rm-screen agent · Folder … · Its first prompt hello · Only this
  one can be allowed: this kind runs any program it is given, so it is never started without asking. · Close / Deny / Allow" → Allow: the
  helper (agent-12, rm-screen) starts. Again with Deny: nothing starts. `rm-helper`: "What to allow · Only this one · More like this · Up to 3
  rm-helper agents in this folder while rm-acp · sky runs, without asking again · Its helpers may ask to start helpers too (you answer
  each)"; More like this + Allow → agent-13, then two more starts with no card (agent-14, agent-15); a fourth: `mesh.helper_limit`
  (limit 3, rule helpers); after one stopped and the grant used up, the next start asks again. **Finding:** the "Can still start N
  rm-helper without asking in …" line with Revoke is not shown anywhere I could find at 0.3.67: not in the agent's full view
  (`aria-label="Helper permissions"` absent while 1 was left), and Home is now a list of agent cards without the agent pane the entry
  names (the component lives in the layout pane, `builtinPanels.tsx`). (Sending the call directly over the agent's mesh pipe with S5 gave
  no card within 2 minutes; through the agent's own `mcp` prompt it works. Not judged.)
- RM-24 pass: browser B (own profile), trusted on WHITE only (`node trust web-… <key>`): the start window on RM-TWO says "RM-TWO has to
  trust this browser once before it starts agents from it, so that only your own devices can start programs there. Agora runs there from
  …\bin\agora.exe, which is not on its PATH: in that folder, in a terminal (on Windows, PowerShell), run this command, check that the
  fingerprint matches the one in Settings > Devices and trust, and answer y. Then choose the folder again:" with `.\agora.exe node trust
  --from-hub`, Copy, "Show the whole path" and "Ask another device to approve"; after the trust on rm-two, `rm-chat` started on RM-TWO and
  its Allow worked ("Permission given run_command", "approved"). Activity: "Started an agent in a folder | rm-two | Done", "Answered a
  request for your OK | rm-two | Done", "Command request from agent-2 | rm-two | Allowed once", and the refused folder choice before the
  trust as "Selected a folder | rm-two | Could not verify the answer." (on 2026-12-03 it showed the raw code). Settings > Devices and trust
  lists the other devices with "Trusted on RM-TWO, WHITE" / "Not trusted on any machine".
- RM-25 pass: browser C (own profile, trusted nowhere): Settings > Devices and trust > Ask another device to approve → "Asked. Open the
  window on a device your machines trust: it shows a card for this browser. Its fingerprint must read 5409-71bb-5247-cead-3f4a-d125."; in A:
  "Chrome · Windows · 0f71 asks to be trusted · Fingerprint 5409-71bb-5247-cead-3f4a-d125 · Compare it with the fingerprint that device
  shows in Settings > Devices and trust. Approve only if they are the same. · On these machines RM-TWO WHITE · All of them, and any machine
  that trusts this device later. · Not now / Approve" → Approve: C "Trusted on 2 machines" and starts a Shell with no command typed. In A,
  Your other devices > C > Remove ("Remove Chrome · Windows · 0f71? Your machines will no longer accept answers from it. This cannot be
  undone here. · Keep it / Remove") → listed "Removed"; C reads "Not trusted yet" and its start is refused ("WHITE has to trust this
  browser once …").
- RM-27 pass (S5 changed, below): from a Shell on WHITE to `rm-two/agent-3`: `send_message` → `message_id`; rm-two's `inbox` holds it once,
  `provenance.node` "white"; Team chat lists it once ("shell · violet 1 → shell · slate 3 · RM-TWO · RM-27 hello from white"; the other
  machine is named by its chip, the words "between machines" are not shown). To `rm-two` with its node stopped: the sender's inbox gets one
  `delivery_failed` "node.offline" from `rm-two/agent-3` with `reply_to` the original message's id. **S5 is out of date:** at 0.3.67 an
  outside process connecting to an agent's mesh pipe is refused, every call answers `mesh.outside_agent`; S5 works when `agora mesh stdio`
  is run from inside that agent's own Shell (done here through a small script typed into the Shell).
- RM-29 pass: S5 (from inside each Shell) as `white/agent-1` and `rm-two/agent-4` on the same project: `task_create` → t-1; the claims: one
  `{"ok":true}`, the other `task.not_open`; `lease_acquire README.md`: one `lease_id`, the other `lease.held` naming `holder_agent_id`
  `white/agent-1`, the path and `expires_at`; with `rm-two`'s node stopped a task created on WHITE (t-4) stays on the hub, and the
  returning `rm-two` lists both tasks. (`rm-two` is a bare `node run` with no holder: its Shells end with its node, as the safety rules say.)
- RM-31 pass: a second hub `hub run --listen 127.0.0.1:17450 --metrics` in its own folder; `metrics-token create rm`: "Metrics token rm: …
  It is shown only now. It can read `/api/metrics` and nothing else (start your Agora with --metrics); …"; `/api/metrics` with it: 200,
  Prometheus text (`# TYPE agora_hub_events_ingested_total counter` …); `/api/audit` with it: 401; `revoke rm`: "Metrics token rm is
  revoked. It fails at its next use." → `/api/metrics` 401. That hub stopped by its own process id.
- RM-32 pass (the signature check only): `Get-AuthenticodeSignature`: NotSigned for both agora.exe 0.3.67 and agora-desktop.exe 0.3.67, as
  expected while there is no signing account (ADR-0077). The release's own ed25519 file signatures were checked (`ssh-keygen -Y verify -n file`).
- RM-34 pass (the window; the terminal client's view not checked): a PowerShell counter (one line a second) in a Shell; `agora down`:
  "9 agents keep running. `agora` brings them back; `agora down --agents` stops them."; `status` with the node down: "agents still running
  without the local service: 9 …"; about 30 s later `agora`: the same holder (pid 20640, as since the run's first start) and the Shell
  still counting with no gap (c 3 at 17:02:04 … c 46 at 17:02:47, one a second). The holder and the agents also survived the RM-36 restart.
- RM-35 pass: `.env` (`KEY=rm-fake`) and `id_rsa` in `$RM\proj`: the project's Files (Board > a task > Files) lists them with a lock icon,
  labelled ".env, kept private" / "id_rsa, kept private" and titled "Kept private: it may hold a secret"; clicking one opens nothing;
  Changes: "A .env · Changed, content hidden" with "Kept private: it may hold a secret"; the terminal client: `o` marks them "private" and
  Enter says "Kept private: it may hold a secret"; `r` shows "Changed, content hidden (+1 -0). Kept private: it may hold a secret". Their
  content never appeared.
- RM-36 pass: C's device id and key were saved from its trust command before Remove. After Remove, `agora node trust --from-hub` offers only
  the terminal client's device (C is not offered again); `agora node trust <C's id> <key>` → "Device web-f65149ca807f0f71 can now answer
  requests for your OK on this machine."; `agora down` ("8 agents keep running. …") + `agora`: the run node's `data/trusted-devices` still
  holds C, C's Settings reads "Trusted on 1 machine" (WHITE) and C starts a Shell there again.
- RM-40 pass (days left; a renewal needs 60 more days): doctor on the run machine "[ok] This machine's connection certificate is valid for 89
  more days. It renews automatically when a third of its life is left and this machine is connected to your Agora." and "[ok] The
  certificate for your Agora is valid for 89 more days. Your Agora replaces it automatically when 30 days are left, without a restart.";
  rm-two the same machine line, 89 days.
- RM-43 pass in part: after those restarts the earlier turns are there once, in order; a short conversation has no "Load earlier messages"
  button. The many-page part (`scripts/e2e-chat-history.mjs`, 40 long turns) was not run here.
- RM-44 pass: `rm-acp2` (`--config-options --bypass-mode`): `rich` shows "Thought" and the tool call; `plan` "0 of 2 done"; during `slow`
  two prompts show "Waiting" and "Sent when this turn ends" ("Waiting for this turn to end."); Stop turn: the call reads "Stopped" (no
  spinner), the note goes, and "queued one" then "queued two" each sit above its own answer. The composer shows Model / Mode / Effort /
  More settings; Mode lists "Default | Turbo (does not ask) | Plan"; Turbo opens "Let rm-acp2 · sky act without asking?" at once and the
  composer says "Answer the request to switch. Nothing has changed yet."; Review: "… It will run commands and change files without asking
  you first, until it ends or you switch it back. · Machine WHITE · Folder … · Setting Approvals · Switch to Turbo · This covers this
  agent's session only. · Close / Deny / Allow" (the raw ids beside the values, seen on 2026-12-03, are gone); after Allow, Mode "Turbo (does
  not ask)" and the bolt "Runs without asking: Acts without asking you first, until it ends or is switched back. Because of: Mode: Turbo".
- RM-47 pass (the window; the terminal client showed the agent "mode Build · model Fake 1 [asks less]"): `rm-acp` (agent-4) through two
  `agora down` + `agora` restarts of the run (RM-36, RM-63): the same agent and session, not under "Stopped", Mode Build and "Asks less"
  kept; `hello again` answered; the earlier turns (the plan, `ask`, `hello`) shown once, in order, with no duplicates.
- RM-49 pass in part (part A's paste probe `rm-paste`/`rm-nopaste` is not in the repository and was not written for this run; the terminal
  client's `b`/`g` not run): Board > "RM-29 while rm-two is away" > Give to an agent: "Start Helper for this task · A new agent for this
  task. You check the agent and the task before it is sent. · Or give it to a running agent of proj." with each running agent (kind,
  machine, model, effort) and "Start a new agent for this task"; `rm-acp · sky` → "Give this task to rm-acp · sky? · Task … · Agent … · Kind
  rm-acp · Machine WHITE · Project proj · The agent gets the task as a message. If it is in the middle of a turn, the task waits until that
  turn ends. The agent keeps its own settings, and anything that needs your OK still asks you. · Back / Give the task" → "Sent to rm-acp ·
  sky." and the card moves to Doing with that agent.
- RM-51 pass in part: a change, an addition (two), a deletion and a rename (`git mv`) plus the two private files: "7 files +6 −2"; All 7 /
  Changed 1 / Added 4 / Deleted 1 / Renamed 1 ("c2.txt was c.txt · Only the name or the permissions of this file changed."); M/A/D/R;
  removed lines with `−`, added with `+`; Unified / Side by side / Wrap lines; "j k next and previous file". Files: "Filter files by name",
  "Find in the file (Ctrl F)", "Copy the whole file". **Not seen:** the reader's "Changed since the last commit" / "Added since the last
  commit" marks (none on a.txt or b.txt at 0.3.67); the File manager's Download not tried.
- RM-53 pass: the same Shell open in browser B at 900×560 and in A at 1440×900: `$Host.UI.RawUI.WindowSize` in it reads 120×29 (B's, the
  smaller); after B left the Shell: 193×42.
- RM-55 pass (the remote sign-in with the password: skip, the hub listens on loopback; listening on all addresses brings the Windows
  Firewall question, which is the person's): `agora password set` from a pipe: "Setting the screen password needs an interactive terminal:
  it is never read from a pipe or a file."; typed in a run Shell: "New screen password (not shown as you type): … Type it again: … Screen
  password set. A sign-in from another machine now needs it; this machine's own browser is never asked. 15 open sessions were signed
  out." (the browsers were signed out); A at `localhost` signs in with the code alone (no password field); Lock → "Locked. Agents keep
  running." with the sign-in page, agents still running; Settings > Sign-in and lock > Screen password "Set" > Change password…: a wrong
  current password → "That password is not right.", the right one → "Saved. Every other window was signed out."; `agora password clear`:
  "Screen password removed. A sign-in code alone is enough again. 1 open session was signed out."
- RM-58 pass in part (Chrome at 100 % only): Settings > Appearance: Dark, Light and System switch at once ("This window shows the Dark
  theme." / "… Light theme."); Choose a theme lists 13 themes per scheme. **Not reached:** the layout presets, Split, Save/Use/Export/Import
  of layouts and Edit theme's contrast line: Home is now a list of agent cards, and the Ctrl K "Layout: …" commands changed nothing I could
  see there; Edit theme opened nothing visible in the headless window. Not judged as a failure.
- RM-59 pass in part: `agora tui` inside a run Shell: machines with memory ("WHITE 764 MB"), agents by kind and colour, helpers nested under
  their parent ("↳ rm-helper · teal"), states (Idle, Finished, Failed, Needs you, "stopped with its machine"); the requesting row "! … Needs
  you" and the footer "2/2 machines · 11 agents · 1 need you"; `s` lists every kind over 5 pages (RM-19); Ctrl-] back to the list. The
  resize redraw and "readers say when they wait" not checked this run.
- RM-60 pass in part: the 0.3.67 release's `agora-desktop-windows-x64.setup.exe` (not a `desktop` workflow artifact: none was run for this
  release), its sha256 = the published `.sha256` and its ed25519 file signature good; `/S` exit 0, `agora-desktop.exe` 0.3.67, the app starts
  (window "Agora") connected to WHITE's own Agora. Connecting it to the run's hub: skip (it would point the person's installed app away
  from their own Agora); the LAN part: skip.
- RM-61 pass: after that kill: `agent-19 rm-acp-resume unknown interrupted resume`, `agent-17 shell unknown interrupted start-again`;
  `resume agent-19`: "Resumed agent agent-19 in …\proj", its pane "The conversation goes on here; what is above is from before it was
  resumed." with the earlier turn kept; `resume agent-17`: "Error agent.session_missing: agent-17 cannot continue its own session. Start it
  again instead."; with `--again`: "Started agent agent-17 again in …\proj (a new conversation)".
- RM-62 pass (the fake-agent part): `ask-kinds allow_always,allow_once` to `rm-acp`: the card shows "Deny | Allow always | Allow" with "rm-acp
  · sky remembers this answer and will not ask again for what it counts as the same request. It decides what that covers and how long it
  keeps it, which may be longer than this session. · In its own words: "Name of allow_always""; Allow always → "Permission given; the agent
  remembers it run_command", "selected:allow_always" and "Asks less" in the composer. In `agora tui`: the row "! rm-acp · sky [asks less]
  Needs you", the side "Alt+Y allows it, Alt+A allow always (asks first; the agent remembers it), Alt+N denies it"; Alt+A opens "Needs you ·
  rm-acp · sky: run_command … · y allows it · A allows it always (the agent remembers it) · n denies it · any other key leaves it waiting"; `A`
  first said "This device is not trusted by that machine yet. … ./agora node trust tui-570916 <key> … Or press a to ask another device of
  yours to approve this one (fingerprint 2bc1-…-a077)"; after `node trust --from-hub --yes --fingerprint 2bc1-…`, Alt+A and `A` →
  "selected:allow_always". (Alt+A now works through the window's terminal, which on 2026-12-03 did not.)
- RM-63 pass: S5 from a Shell to `#rm` (`delivered_to` 9; the project is shared with `rm-two`): Team chat shows a channel "#rm" with
  "shell · violet 1 → #rm · RM-63 hello"; after a reload, in a second tab, and in the first tab after `agora down` + `agora` (hub restarted,
  "2 machines online" again) without a reload, the message is there, with no new message sent. (The entry's "the window cannot send
  there" is out of date: Team chat now has a "To … · Write to the agents… · Agents read this as information, not as an order." box.)
- Skips: RM-01, RM-30 (Linux and macOS only); RM-08 (needs an SSH target); RM-09, RM-17, RM-22, RM-28, RM-48, RM-50, RM-52 (not built);
  RM-46 (nothing in the release); RM-23, RM-33, RM-37, RM-38 (only in a disposable OS account or VM, #900); RM-26 (needs a second
  person); RM-45, RM-54, RM-56, RM-57 (need a person, a real phone, a tailnet, a real tunnel); RM-39, RM-41, RM-42, RM-64, RM-65 (not run in
  this session: RM-41's takeover and RM-42's preview need a disposable second hub and a preview origin this run did not set up; RM-39
  passed on Windows 2026-11-21, RM-64 and RM-65 on 2026-11-30).
- RM-66 to RM-73 skip: added to the checklist (t-6176) while this run was going; each needs its own disposable setup (flows offered on a
  board, two projects, an owner's grant between two nodes, an HTTPS Git fixture, a three-machine record, a release fixture, a transcript
  kind, two enrolled Clipboard profiles), so they were left for a follow-up Windows run: [at 0.3.68 on 2026-12-12](#follow-up-at-0368-2026-12-12).

## Finding

- **RM-21: a helper permission cannot be revoked from the window.** After "More like this" (up to 3 `rm-helper` without asking), the line
  "Can still start N rm-helper without asking in …" with Revoke (`HelperGrants`, `helper-grant-line`) did not appear in the agent's full
  view while one start was left, and Home is now a list of agent cards without the agent pane that renders it
  (`apps/web/src/layout/builtinPanels.tsx`). The grant itself works and ends when used up. Added to `docs/backlog/follow-ups.md`.

## Checklist steps out of date (0.3.67)

- **S5:** an outside process that connects to an agent's mesh pipe is refused (every call answers `mesh.outside_agent`). Speaking as an
  agent now means running `agora mesh stdio --socket <the agent's socket>` from inside that agent's own Shell (RM-27, RM-29, RM-63 did so).
  Sending `mcp agent_start …` as a prompt to `rm-acp` (RM-21) is unaffected.
- **Starting from Home:** Home has no "Start an agent" button; the start window opens from Ctrl K > Start an agent, a project's actions
  or a machine. Home's agent pane is gone (RM-21's Revoke, RM-58's layouts).
- **RM-14:** the agent header has no shared-folder icon with "Shared folder · changes belong to the workspace"; the Changes panel says
  "WHITE · Shared folder · …".
- **RM-27:** Team chat names the other machine with a chip; the words "between machines" are not shown.
- **RM-51:** the file reader shows no "Changed since the last commit" / "Added since the last commit" marks.
- **RM-63:** Team chat can send now ("Write to the agents… · Agents read this as information, not as an order.").

## Observations

- The 2026-12-03 observations about raw ids are gone: the mode-switch card reads "Setting Approvals · Switch to Turbo", and a refused
  folder choice reads "Could not verify the answer." in Activity.
- Alt+A now reaches the terminal client through the window's terminal (on 2026-12-03 it arrived as ESC and the letter apart).
- `rm-two`'s bare `node run` was found ended once, with no line in its log; a second hard kill of the run's node and supervisor left it
  running, so the cause was not found. It is a bare `node run` (no supervisor), as S3 sets it up.
- The start window lists the installed built-in kinds and the ACP registry's untested ones ("Not tried in Agora yet"), 26 of 40 found here.

## Follow-up at 0.3.68, 2026-12-12

The rows added during the run above (RM-66 to RM-73), the Shell's new PowerShell 7 (t-6250) and Rename… on a machine card, at Agora
**0.3.68**, by the same agent session on WHITE (t-6320), after WHITE's own node and desktop app went to 0.3.68. The same rules as above:
a disposable run folder, processes started outside the session's job, WHITE's own node and its 11 agents untouched, headless browsers only.

- **Agora:** 0.3.68, a copy of the installed `agora.exe` (sha256 `f2db5250…cc62f5e32`, the published file); `agora-fake-agent` from
  the `v0.3.68` tag (`75307e476`, release profile).
- **Run folder:** `$RM` = `%TEMP%\agora-rm-20261212T000511`: its hub and node on 127.0.0.1:7453 as above (S0 to S4), `rm-two` as above,
  and a third bare node `rm-three` (`COMPUTERNAME=RM-THREE`, its own `HOME` inside the run for RM-72, and for RM-69 the stand-in's
  certificate with `http.sslBackend=openssl` in its environment). No Shell manifest in the run's home, so the built-in Shell was used.
  Browsers A and B as above, each trusted on the run's node; A also on rm-two and rm-three.
- **Result:** of the 10 checks, 6 pass (the PowerShell 7 Shell, Rename…, RM-68, RM-69, RM-72, RM-73), 3 pass in part (RM-66, RM-67,
  RM-71), 1 skip (RM-70), 0 fail, and three findings (below).

### Results at 0.3.68

- **PowerShell 7 Shell (t-6250) pass:** the built-in Shell started on the run's node and on rm-two reports `$PSVersionTable` "Core
  7.7.0" from `…\WindowsApps\Microsoft.PowerShell_7.7.0.0_x64__…\pwsh.exe` (the Store PowerShell 7), in the chosen folder; `ping -t` stops
  on Ctrl+C; the width reaches it (193 columns at 1440×900). The start window says under Agent: "Opens PowerShell. With confinement on,
  it opens Command Prompt."
- **Rename… on a machine card pass (finding 1):** Machines › "More for RM-TWO": "Copy machine ID | Rename… | Agent settings | Clean up
  workspaces | Let this machine take over… | Let agents start agents…". Rename… asks for a name ("Its id stays rm-two, so its agents,
  roles, history and permissions stay with it. Leave it empty to show its host name."). "RM Two renamed" shows on the card with "Windows ·
  RM-TWO · 0.3.68", stays after a reload, and `agora hub machines` says `rm-two · shown as "RM Two renamed"`; an empty name gives "RM-TWO"
  back.
- **RM-66 in part (finding 3):** rm-three's own board for the project `repo` (`board.local_review` and `flow = give_and_check` in its
  policy) with three fake adapters (`probe`, `--adapter --relay-session`, as `scripts/e2e-flow.mjs`); the relay socket works on Windows.
  The board card on RM-THREE has Tasks, Team, Flow and Workspaces; Flow has no flow yet, and Set up a flow offers the machine's choice
  "give_and_check" and the template `lead-dev-review`; the step editor writes the changed check back
  (`argv = ["git", "ls-files", "--error-unmatch", "pass"]`). Start flow stays off ("Developer has no running agent"): the team never
  reached the board, so no flow started and no card moved (t-6375).
- **RM-67 in part (finding 2):** a post to "Everyone in proj" (3 agents on 2 machines) from Team chat says "Sent to 3 agents."; the room
  shows it, "Everyone in proj3" says "No messages yet", and after a reload it is still in proj's room only. At phone width (390×844) More ›
  "Team chat 1 unread" opens the folders (`#/messages`), then the room, then the message. Each agent's own unread count was not checked.
- **RM-68 pass:** Machines › More for RM-THREE › "Let agents start agents…" for the project `repo` (rm-three's clone of the RM-69
  fixture), "Any agent of the project", `rm-acp` only, its folder: the card says "Agents start agents in repo · until Sat, Dec 19 · 0
  running", and rm-three's log "start grants: set for 127.0.0.1/repo#ae4a6d3…". A Shell on rm-two in a clone of the same project called
  `agent_start` {kind `rm-acp`, node `rm-three`, its folder, a prompt} on its own mesh socket (S5) and got `{"agent_id":"rm-three/agent-9"}`
  at once, without a card; rm-three's agent list has it running, and Activity has "rm-two · Asked another machine to start a helper ·
  rm-three" and "rm-three · Another machine answered a helper's start · rm-two · started". Its page says "RM-THREE | repo | main | …
  started by shell · slate" and shows its first prompt (the asking machine is named only in Activity). "Stop letting agents start agents
  in repo" ("The agents already running keep running.") ends it: the card's line is gone, and the log says "start grants: ended". The
  dialog opens with "The project's leader" and every kind ticked. A clone whose `origin` was removed is another project (the project id
  carries the remote): its request raised the person's card "shell on rm-two asks to start a rm-acp agent here on RM-THREE … Deny /
  Allow", and Deny answered the asker `mesh.start_denied`.
- **RM-69 pass:** `scripts/e2e-start-clone.mjs`'s stand-in (`git http-backend` behind a self-signed certificate) on 127.0.0.1:9443. Start an
  agent › RM-THREE › Clone a repository into a folder of the run: a progress line ("Receiving objects: 75% (3/4), 3.25 MiB | 521.00
  KiB/s"), done in about 9 s; the folder holds the fixture's files at its commit, and the dialog goes on with it chosen ("main · The agent
  will work in this folder."); `rm-acp` started there. The stalling address: after a reload the same job shows ("Starting the clone… |
  Cancel the clone"), and Cancel gives "The clone was cancelled." with the folder gone. On Windows the node's git needs
  `http.sslBackend=openssl` for `GIT_SSL_CAINFO` to count: with the default schannel the clone failed ("The clone failed (exit code 128).",
  `SEC_E_UNTRUSTED_ROOT` by hand).
- **RM-70 skip, as on Linux and macOS:** no saved record ("No saved address yet. …"), no standby grant, and `agora hub record --takeover
  rm-two --voter rm-three --days 1` answers "This machine has no terminal key (tui-device.p8). Sign in once with `agora tui` from this
  machine as the owner, then try again." ADR-0086 Amendment E lists a Windows machine only as a voter until ADR-0077 signing is live, so
  an all-Windows group has no candidate.
- **RM-71 in part, as on macOS:** Settings › About and updates lists this window, the Agora and each machine at 0.3.68; Check now →
  "Checking…" → "No newer version was found." after about 10 s (the default release feed; no isolated feed was built). Get it was not
  offered, and no update ran from the window.
- **RM-72 pass:** a transcript kind on rm-three (its `HOME` inside the run) with the fixture of `scripts/e2e-terminal-chat.mjs`. The full
  view starts on Terminal; Conversation shows the request and the first reply with a composer; a line sent from it reached the terminal
  and came back through the file, then the Bash step and the answer, in file order, the request and the line once each, with no "Load
  earlier messages"; back on Terminal the composer is gone. The agent's pane offers Terminal and Conversation and shows the same.
  `plainsh` (no `[transcript]`) and the Shell have no switch. The fixture's `sh` does not run as written on Windows (below).
- **RM-73 pass:** browsers A and B, the same owner. Both enabled Clipboard (Ctrl Shift K › Clipboard) and matched B's code from A and back.
  A copied a made-up line from `rm-acp`'s draft (right-click Copy; the draft then emptied, never sent): its Clipboard tab says "WHITE ·
  rm-acp · rose | Sent". In B, with the same agent's draft focused, the Clipboard tab offered the line with "Paste into rm-acp · rose"; it
  put exactly that text in the draft, with nothing sent to the agent. Clear clipboard in A: A's and B's Clipboard windows both say "Your
  shared clipboard is empty."

### Findings at 0.3.68

1. **Activity shows the raw "node.rename".** The hub audits `node.rename`; the window looks up `audit-action-node-rename`, and the
   locales have `audit-action-noderename` only. agent-225 adds the key.
2. **Team chat's "From me" is empty after a reload.** The folders file a post by `isMine`, which is kept in the window's memory only
   (`apps/web/src/net/teamChatPost.ts`). Before a reload the person's post is in "From me" with the sender "You"; after a reload, or in
   another window, it is in "To me" with the sender "Owner", and it counts one unread in its own room. t-6367.
3. **A machine's own board cannot get a team on 0.3.68 once the hub holds one.** `agora team lead/role … --hub-dir` answered with team
   versions up to 9, but rm-three's board kept version 0: its Team tab says "No leader yet" and the agents' `team_status` version 0. The
   window's Choose leader › Make leader then answers "Someone changed the team first. Look at it again, then choose again." every time.
   Shells ("A plain terminal") cannot take a role at all. The cause: the hub answered team changes from a copy of its own while rm-three
   still wrote that board (t-6375: the hub forwards them to the machine, and `agora team` reads that machine's team).

### Checklist steps out of date (0.3.68, Windows)

- **RM-69:** Git for Windows' default schannel ignores `GIT_SSL_CAINFO`; give the node `http.sslBackend=openssl` too
  (`GIT_CONFIG_COUNT=1`, `GIT_CONFIG_KEY_0=http.sslBackend`, `GIT_CONFIG_VALUE_0=openssl`).
- **RM-72:** the `sh` fixture of `scripts/e2e-terminal-chat.mjs` does not run on Windows as written: the agent's `sh` has no `/usr/bin` on
  its PATH (`sleep`, `tr`), and its `read` got an empty line from the console, even typed straight into the terminal. This run used a
  Windows copy (Windows PowerShell's `[Console]::ReadLine()`, full paths). `scripts/fixtures/terminal-chat-agent.cjs` (2ded33f1f, a
  Node.js agent) now serves Windows.

### Observations at 0.3.68

- A transcript agent whose fixture exited at once (the missing `sleep`) was later running again with its file rewritten, so its
  Conversation showed "This agent's conversation file is gone, so its chat stops here. …" and then the conversation again. What started
  it again was not found; the corrected fixture did not do it.
- Home shows the panes of the agents opened before, so the e2e's `[data-agent-row]` list was not there; an agent's card opens its pane.
