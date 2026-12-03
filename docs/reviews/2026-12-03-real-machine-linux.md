# Real-machine run on Linux, 2026-12-03 (roadmap M1.1, t-936)

The Linux run of [the real-machine checklist](real-machine-checklist.md), RM-01 to RM-65, at Agora **0.3.52**, after [the macOS
run](2026-12-03-real-machine-macos.md) and [the Windows run](2026-12-03-real-machine-windows.md) of the same day. An agent session
(Claude Code) ran it on `gmktec-ubuntu`, which also runs its own Agora node linked to the hub on blackview. Every step used disposable
homes inside the run folder and the run's own hub on loopback, and stopped only processes the run had started (checked by command line
and `AGORA_HOME` first). The machine's own node, its agents, `~/.agora` and its login service were not touched; the global Git
configuration was not changed.

- **Agora:** 0.3.52, the installed binary (RM-10 updated a copy only). `agora-fake-agent` was built from the `v0.3.52` tag (release
  profile).
- **Machine:** gmktec-ubuntu, Ubuntu 26.04 (Linux 7.0), x86_64, 16 cores; shells `sh` (dash) and bash.
- **Browser:** Chromium 1255 (Playwright's build) driven by `playwright-core` 1.65, headless, CSS 1440×900 at 100 %, dark unless a step
  says light. Profile A trusted on the run's nodes with `agora node trust --from-hub --yes --fingerprint` (S4); profile B for RM-25 and
  RM-36; profile C as the second person in RM-26. Firefox and Safari were not run. **Terminal client:** `agora tui` under `script(1)`
  at 80×24, 120×40 and 160×45, its screen read back by replaying the bytes into `@xterm/headless`.
- **Run folder:** `$RM` = `~/agora-rm-20261203T224541-0CYf` (deleted after the run): the run hub on 127.0.0.1:7443 (S1: hub and node,
  no other machines, no login start, `--resume ask`), S3's `rm-two` (home `$RM/two`, project `$RM/proj2`, a clone of `$RM/proj`),
  RM-06's fresh home (hub on 7444), RM-07's joiners `rm-join` and `rm-join2`, a metrics hub for RM-31. Manifests (S2): `shell`,
  `rm-screen`, `rm-acp`, `rm-acp-resume`, `rm-acp2`, `rm-chat`, `rm-probe`, `rm-helper`, `rm-missing`, `rm-env` and `rm-noenv` (RM-39),
  `rm-paste` and `rm-nopaste` (RM-49). Confined agents (RM-23, RM-33, RM-37 to RM-39) ran on the run's node only, with `sandbox =
  worktree` in `$RM/home/data/policy`; with ADR-0098 the generated Git configuration stays in `$RM/home/data/git-config/`.
- **Result:** 46 pass (several in part, said where), 0 fail, 19 skip. The findings are listed below and were sent to
  agent-113; none blocks a release.

## Results

- **RM-01** **pass**: window start (Shell, $RM/proj) "main · The agent will work in this folder. Existing files and the current branch
  are kept."; echo 40 ms; pwd=$RM/proj; a.txt; git status untracked; Files (Open Files beside) a.txt "A"; Changes "What shell · sky
  changed" 1 file +1 −0 Added a.txt "+ hello"; Actions > Close agent > "Close shell · sky? Ends this agent. Its conversation stays in
  the closed list until you remove it." Keep it running / Close agent; closed tab: "Its terminal is gone. This is what it left behind."
  Left behind "1 file changed" "Review the changes".
- **RM-02** **skip**: Windows only.
- **RM-03** **pass**: My machines: gmktec-ubuntu "Linux · 0.3.52 · heard 43 seconds ago" Online and rm-two "Linux · 0.3.52 · heard 42
  seconds ago" Online (2 of 2); a Shell on each (typing works on both, RM-01/RM-24). Observation: an Online machine reads "heard 43
  seconds ago".
- **RM-04** **pass**: rm-two's node (pid checked: AGORA_HOME=$RM/two) frozen with kill -STOP for 60 s: `agora hub machines` said "rm-two
  · offline, last seen …" 19.4 s after the freeze; the window (second freeze) "rm-two offline · 25 sec" 21 s after; online again within
  0.1 s of kill -CONT, by itself; its Shell and rm-chat still running (`agora agent list`).
- **RM-05** **pass** (the 24-hour "old" section: skip, no machine that old): CLI forget while online: "Nothing was forgotten: this
  terminal cannot answer. Run it in a terminal, or add --yes." and with --yes "rm-two was not forgotten (node.online)." (exit 1);
  rm-two stopped (Ctrl-C), Machines card "Not coming back? Forget…" → "Forget rm-two? It and its finished agents leave every window.
  Its history and usage stay. If it connects again, it comes back." with "Also refuse it if it connects again" (Keep / Forget rm-two) →
  gone from the window and `agora hub machines`; `forget --old`: "No machine is old: every machine was seen in the last 24 hours."
- **RM-06** **pass** (the `agora service` part: skip, this machine has its own agora-node login service): fresh home $RM/fresh, `agora
  --ui tui` in $RM: the first question once; 1; n; "Bring agents back by themselves after a restart? [Y/n]" n → "Agents will not come
  back by themselves after a restart; the window offers to bring each one back. `agora --resume auto --save` turns it on again."; n to
  the login question → "Agora will not start by itself when you log in. …"; the terminal client opened signed in ("1/1 machine · 0
  agents · 0 need you", "Pick up where you left off"); status: hub 0.3.52 on 127.0.0.1:7444 (next free port), node 0.3.52. Node (79 s
  old, pid checked) killed with kill -9: back by the next status 42 s later, "restarted once in the last 10 minutes; the last crash:
  signal 9, less than a minute ago". `agora down` stopped node and hub with their supervisors; no process with that home left.
- **RM-07** **pass** in part (loopback hub; discovery on the network and a join by an address the certificate does not name: skip, they
  need the run hub on a LAN address, and the certificate names localhost, gmktec-ubuntu and 127.0.0.1, every loopback way in): `agora
  pair open`: "Your hub is open for new machines for 10 minutes." + "This hub listens on this computer only (127.0.0.1:7443), so
  another machine cannot reach it. …" listing the machine's addresses, "Another Agora on this same computer can join now: run `agora
  join 127.0.0.1:7443` there. …", fingerprint D378 8F16 609D F63A 6292 749A. `agora join 127.0.0.1:7443 --id rm-join` (home $RM/j1):
  "Number 332-084. Approve this machine on the hub: …"; hub "New machine "rm-join" (linux, 127.0.0.1) wants to join. Number 332-084. Is
  it the same number on that machine? Approve it? [y/N]"; n → "Denied. Nothing was given to that machine." / joiner "The owner said no.
  Nothing was saved." (exit 1). Again, y → "Approved. "rm-join" is joining." + "Your hub is closed to new machines again."; joiner
  "Joined. This machine is "rm-join". The hub's certificate authority fingerprint (SHA-256) is D3:78:8F:16:…" then offered the run
  browser to trust (answered no: "Nothing was trusted."); `pair status` "Closed to new machines."; its node started with `agora` →
  `agora hub machines` "rm-join · online". Window answer (rm-join2, home $RM/j2): on load three modals at once: the join card ("A new
  machine wants to join · Name rm-join2 · System Linux · Address 127.0.0.1 · Runs out in 1 min · Number 112 253 · Deny / Numbers
  match…"), "Confirm your Agora's address", and the alert "A new machine wants to join / An agent needs you / … Later / Review" (as
  macOS F2, t-959: stacked, and worded for an agent); Numbers match… → "Do the two numbers match exactly? Go back / Yes, the numbers
  match" → joiner "Joined. This machine is "rm-join2"…"; the asking `pair open` printed "Answered in a window: "rm-join2" was approved
  and is joining." (#942 fixed).
- **RM-08** **skip**: no throwaway SSH target. A target in this same account would run `systemctl --user enable --now
  agora-node.service` (ssh_install.rs LINUX_UNIT), the name of this machine's own login service, on the same user manager; no sshd is
  installed either.
- **RM-09** **skip**: not built.
- **RM-10** **pass**: a copy at $RM/bin/agora (sha256 edffee9d…, the installed 0.3.52), release key from the v0.3.52 tag: `--check`
  "Agora 0.3.52 is the newest release." (exit 0); `--version 0.3.51` "Installing 0.3.51, which is older than this program (0.3.52),
  because it was asked for by name." → "Updated to Agora 0.3.51. Running agents keep going; restart the node to use the new version.",
  `--version` 0.3.51; `--version 0.3.52` → "Updated to Agora 0.3.52…", 0.3.52; with a wrong key file: "The download's signature is not
  valid for the pinned release key. Nothing was changed." (still 0.3.52); the machine's own ~/.local/bin/agora unchanged (same sha256).
- **RM-11** **pass** (fake agent; the real-agent part needs a person): rm-screen (agent-2) by `agora agent list`: working at 2 s,
  blocked at 22 s, idle at 42 s; a second one (agent-3) sampled in the window every 5 s: "Working" 0–15 s, "Needs you · 0 sec" from 20
  s ("· 10 sec" at 30 s), "Idle" at 40 s, in the list and on its tile; in the full view the state badge's title is "Why is this shown?
  Read from what is on the agent's screen."
- **RM-12** **pass** (fake agent; real agents need a person): rm-acp (agent-4) opens as a chat; `plan` shows the plan ("read the code",
  "fix the bug", "1 step"), "Edited a file — edit a.rs" with its diff (− old / + new) and "1 file changed +1 −1"; `ask` → "rm-acp ·
  teal wants to run a command · gmktec-ubuntu · run_command · ls · Full request · Deny / Allow"; Allow → "Permission given
  run_command", agent "allowed"; `hello` echoed "hello".
- **RM-13** **pass** (the registry part: skip, no registry is published): rm-chat (agent-5): `ask` → "rm-chat · violet wants to run a
  command · run_command · ls", Allow → "Permission given", agent "approved"; `cwd` → {"cwd":"$RM/proj","session_cwd":"$RM/proj"};
  `crash` sent after each restart (`agora agent prompt`): restarts at about 1, 2, 4, 8 and 16 s, the conversation saying "The agent
  stopped unexpectedly. Agora is starting it again (attempt N); …" for N = 1–5, then "The agent stopped unexpectedly again after 5
  restarts (last exit code 3), so Agora stopped starting it again. Start a new agent to go on."; `agora agent list` "stopped"; the
  window, on a fresh load: "Ended with an error (exit code 3)" and the input off ("This agent has ended, so it cannot take a
  request.").
- **RM-14** **pass**: with one wording finding (F1): Start an agent > Browse folders opened at $RM/proj ("No folders here.") > Use this
  folder > Shell > Start: `pwd` $RM/proj, branch main (start window: "main · The agent will work in this folder. Existing files and the
  current branch are kept."); again with "Create an isolated working copy" checked: `pwd` $RM/home/worktrees/shell-1a23dc562906 on
  agent/shell-1a23dc562906. After `agora agent stop` of both, the worktree and its branch stay (`git worktree list`). F1: with the box
  checked the start window still says "The agent will work in this folder. Existing files and the current branch are kept."
  (StartAgent.tsx:336 shows start-in-directory whatever the box says).
- **RM-15** **pass**: Start an agent > rm-probe > How it acts > Don't ask: the start window shows "Let the agent act without asking?
  With "Don't ask" chosen, the agent runs commands and changes files without asking you first, for as long as it runs." with "Start
  without asking", and Start is disabled until it is pressed (then "This agent will act without asking you."); started agent-8; its
  probe's arguments end with --fake-skip-permissions (probe-3851191.json, cwd $RM/proj); its rows carry a red (text-risk) mark, role
  img, named "Runs without asking: Started so that it acts without asking you first". The earlier probes started without the option
  (RM-16) do not have it.
- **RM-16** **pass**: Start an agent > rm-probe, Model m1, Effort high: "rm-probe will start with Model: m1, Effort: high."; its probe's
  arguments end with --fake-model m1 --fake-effort high (agent-9). From rm-acp (agent-4) `mcp agent_start
  {"kind":"rm-probe","settings":{"model":"m1"}}`: alert "rm-acp · teal wants to start another agent … Review shows its folder, prompt
  and settings in full before you answer."; Review: "rm-acp · teal on gmktec-ubuntu asks to start a rm-probe agent · Folder $RM/proj ·
  Model m1 · Its first prompt: No prompt: it starts and waits. · Only this one can be allowed: a start with its own model or effort is
  always asked." (Close / Deny / Allow); denied.
- **RM-17** **skip**: not built.
- **RM-18** **pass**: for `agora doctor` (the install needs a person: no signed agent list can be made yet): 55 agent descriptions
  loaded; each kind named as found ("`claude` is found, installed by you", the rm-* kinds, wstack) or not ("this machine cannot find
  `codex` in its PATH. …", agy, opencode, rm-no-such-program); "40 agents of the ACP registry are known here, untested in Agora; 22 of
  them find their program on this machine."; "Everything Agora needs is in place."
- **RM-19** **pass**: manifest rm-missing (launch rm-no-such-program): the start window lists it under "Not installed"; Settings >
  Agents: "rm-missing · Not installed" and "This machine cannot find rm-no-such-program in its PATH."; `agora agent start rm-missing`:
  "Error agent.program_missing: rm-missing did not start: this machine cannot find rm-no-such-program in its PATH. Install it there, or
  start the node from a terminal where rm-no-such-program runs." (exit 1); `agora tui` > s: "Start which agent on gmktec-ubuntu? … (1
  of 4)" and "Not found on this machine: Antigravity (structured) (`agy`), Codex (`codex`), opencode (structured) (`opencode`),
  rm-missing (`rm-no-such-program`). The machine cannot find their programs in its PATH. …".
- **RM-20** **pass**: rm-acp (agent-4) and others running; kill -9 of the run's node and of its holder `agora hold --home $RM/home`
  (both checked by command line and AGORA_HOME): the supervisor started the node again 30 s later without them. The window lists them
  under "Stopped" with "Stopped with its machine", each with Resume (rm-acp, rm-acp-resume, rm-chat on rm-two) or Start again (Shell,
  rm-probe); each such row also reads "Finished" (as t-953 item 4). Resume on rm-acp in the window → agent-4 running again in $RM/proj
  (no conversation: the fake says loadSession false). `agora down` ("3 agents keep running. `agora` brings them back; …"), then `agora
  --ui none --resume auto` (the machine file keeps resume = "ask": the flag is for that start): the kept agents back running. Then kill
  -9 of node (`agora node run --resume auto`) and holder again: after the supervisor's restart rm-acp and rm-acp-resume were running by
  themselves, the Shell left interrupted with start-again; status "restarted once in the last 10 minutes; the last crash: signal 9, …".
  The "Stop it" case (an agent still running from before) was not made. The checklist's "Stopped when the machine shut down" is now
  "Stopped with its machine".
- **RM-21** **pass**: from rm-acp (agent-4) `mcp agent_start {"kind":"rm-screen","prompt":"hello"}`: alert "rm-acp · teal wants to start
  another agent … Review"; its card "rm-acp · teal on gmktec-ubuntu asks to start a rm-screen agent · Folder $RM/proj · Its first
  prompt hello · Only this one can be allowed: this kind runs any program it is given, so it is never started without asking." (Close /
  Deny / Allow); Allow → agent-13 rm-screen, listed "started by rm-acp · teal" under its parent; again with Deny → nothing started (the
  fake says "waiting": it stops listening after 3 s, so what the agent is told is not on its screen). `mcp agent_start
  {"kind":"rm-helper"}`: "What to allow: Only this one / More like this — Up to 3 rm-helper agents in this folder while rm-acp · teal
  runs, without asking again" + "Its helpers may ask to start helpers too (you answer each)"; More like this + Allow → a helper; the
  next call started one with no card (`{"agent_id":"agent-16"}`). The parent's pane on Home: "Can still start 2 rm-helper without
  asking in $RM/proj" with Revoke; after Revoke the line is gone and the next call brought a card again (denied).
- **RM-22** **skip**: not built.
- **RM-23** **pass**: `sandbox = worktree` in $RM/home/data/policy, node restarted (`agora doctor`: "Agents can be confined to their
  workspace on this machine (the node's policy: worktree)."; `agora agent start` said the two running agents keep running unconfined
  until started again). A Shell with an isolated working copy (agent-19, W = $RM/home/worktrees/shell-1a23dd553b10, under the home):
  `cat ../rm-sibling/secret.txt` and `touch ../rm-sibling/out`: Permission denied; `cat $RM/outside.txt`: Permission denied; `touch
  $RM/home/x`: Permission denied (nothing made); `touch in-worktree.txt` made it; `git add -A && git commit -m t` made commit 734c42d
  on agent/shell-1a23dd553b10 but printed "error: Unable to create '$RM/proj/.git/packed-refs.lock': Permission denied" (F3).
- **RM-24** **pass**: start window on rm-two: "rm-two has to trust this browser once before it starts agents from it, so that the hub
  alone can never run programs there. In a terminal on rm-two, run this command, check that the fingerprint it shows matches "This
  device", and answer y. Then press Start again:" + `agora node trust --from-hub` + Copy; no Start button. Settings > This device:
  "Trusted on 1 machine" (of 2), with the `agora node trust web-… <key>` command. Then, after `agora node trust --from-hub --yes
  --fingerprint be72-…` on rm-two (AGORA_HOME=$RM/two): Shell on rm-two started from the window (hostname; pwd → proj2); rm-chat on
  rm-two, `ask` → card "rm-chat · rose wants to run a command · rm-two · run_command · ls" Deny/Allow; the "An agent needs you" modal
  (Later/Deny/Allow) covered the page and the "Confirm your Agora's address" card at once (stacked modals, as macOS F2 / t-959); Allow
  → "Permission given run_command", agent "approved". Activity: "Started an agent in a folder" (rm-two ×2, gmktec-ubuntu), "Answered an
  approval", "Command request from agent-2 · Allowed once"; 44 PreviewList rows by then (t-953 item 1).
- **RM-25** **pass**: browser B (a second profile) signed in with an `agora web` code: Settings > This device "Not trusted yet",
  fingerprint 16aa-4c8f-b7aa-d41f-da86-6131 > Ask another device to approve. In A: "Chrome · Linux · 792a asks to be trusted ·
  Fingerprint 16aa-4c8f-b7aa-d41f-da86-6131 · Compare it with the fingerprint that device shows under "This device". Approve only if
  they are the same. · On these machines gmktec-ubuntu, rm-two · All of them, and any machine that trusts this device later. · Not now
  / Approve" → Approve: both nodes logged "endorse web-adec… by=web-18cd… trusted"; B "Trusted on 2 machines" and started a Shell
  (agent-24) with no command typed. In A: Your other devices > Remove ("Remove Chrome · Linux · 792a? Your machines will no longer
  accept answers from it. This cannot be undone here. Keep it / Remove") → node log "revoke web-adec… revoked"; B "Not trusted yet" and
  its start window shows the trust notice instead of the agents. (The first Remove in the list was the terminal client's device,
  removed by mistake and left so.) F5: while B was trusted by endorsement, `agora node trust --from-hub` still listed it as "a device
  this machine does not trust yet" (trustcli.rs `candidates` offers an endorsed device, one with an end, as New).
- **RM-26** **pass** in part, with one finding (F6; the terminal client's f/s/x keys, the owner/member role switch while it is open,
  and the viewer's footer were not run): `agora hub user add rm-viewer --role viewer` → a sign-in code; signed in with it in a third
  browser profile: "No project is yours yet. You see only the projects you were given access to. Ask the owner to add you to one; …"
  (no "Connect your first machine"; the list says "No machines connected yet."). `agora hub user projects` lists gmktec-ubuntu/proj
  with its folder (and the two worktree projects, rm-two/proj2); `grant rm-viewer gmktec-ubuntu/proj` → the project's agents appear;
  `grant … gmktec-ubuntu/nosuch` → "This hub knows no project called nosuch on gmktec-ubuntu. `agora hub user projects` lists the
  projects you can give access to." (exit 1). As the viewer: no start, Start again or prompt; an agent's view says "You can watch here.
  A member or the owner talks to this agent." with no input. `role rm-viewer member`: before its browser was trusted on the machine,
  Browse folders said "The folder could not be listed." and choosing $RM/proj gave the machine-trust notice; after `agora node trust
  --from-hub --yes --include-others --fingerprint 67c8-…` (the run's own member device, listed under "Devices of other people on this
  hub"), Browse opened at $RM/proj ("No folders here."), `/` and $RM/proj2 were refused with "Your role does not let you choose this
  folder. Ask the owner.", and a Shell started in $RM/proj (agent-28). Activity (Person column) lists rm-viewer's actions with "session
  2dfd70" ("Started an agent in a folder", "Selected a folder", "Opened a conversation", "Listed agent kinds") and no pair.status or
  UsageReport row; some rows show raw names and codes ("DirectoryList", "approval.signature_invalid", "auth.forbidden"; as t-953 items
  1 and 5). F6: for a member whose browser the machine does not trust yet, Browse folders says "The folder could not be listed."
  instead of the trust notice the start window gives; and the member's Known folders list the two worktree projects it was not granted
  (gmktec-ubuntu · shell-1a23dc562906, shell-1a23dd553b10).
- **RM-27** **pass**: a Shell on each machine (gmktec-ubuntu agent-22, rm-two agent-3), each speaking through its own `agora mesh
  stdio`: send_message to rm-two/agent-3 → message_id; rm-two's inbox has it once, from gmktec-ubuntu/agent-22 with provenance.node
  gmktec-ubuntu; the reverse direction too (from rm-two/agent-3). Team chat lists each once with "between machines". rm-two's node
  stopped (Ctrl-C), then a send_message to rm-two/agent-3: a delivery_failed with body node.offline (provenance.node rm-two) in the
  sender's inbox within 1 s.
- **RM-28** **skip**: not built.
- **RM-29** **pass**: as gmktec-ubuntu/agent-22 task_create "RM-29 task" → t-1; task_claim t-1 from agent-22 → {"ok":true}, from
  rm-two's Shell → task.not_open; lease_acquire README.md (ttl 60 s) from agent-22 → lease l-2 with expires_at, from rm-two →
  lease.held with holder_agent_id gmktec-ubuntu/agent-22, path and expires_at; rm-two's node stopped, task_create "RM-29 made while
  rm-two is down" → t-3 (the board stays on the hub); rm-two started again, a new Shell there: task_list holds both (t-1 claimed, t-3
  open).
- **RM-30** **pass**: one `agora mesh stdio --socket $RM/home/m/agent-22.sock` kept open (a Shell's bridge): workspace_status answered;
  during `agora down` a call got `mesh.unavailable`; after `agora` the next call on the same running bridge answered the full status,
  with no restart of the bridge.
- **RM-31** **pass**: `agora hub run --listen 127.0.0.1:17450 --hub-dir $RM/mhub --metrics`; `agora hub metrics-token create rm`; curl
  with the token on /api/metrics → 200, Prometheus text ("# TYPE agora_hub_events_ingested_total counter" …); the same token on
  /api/audit → 401; `revoke rm` → "Metrics token rm is revoked. It fails at its next use."; /api/metrics then 401.
- **RM-32** **skip**: Windows only.
- **RM-33** **pass** in part (the made-up identity: skip, it needs a disposable OS account; this account's global Git configuration was
  not changed): in the confined Shell GIT_CONFIG_GLOBAL = $RM/home/data/git-config/agent-514d71fb…; `git config --global --list` holds
  only user.name, user.email, core.excludesfile and core.attributesfile (the allow-listed keys, values from this account's
  configuration); the commit carries that identity.
- **RM-34** **pass**: a Shell (agent-22, sh pid 4004022) running the counter; `agora down` ("3 agents keep running. …"); `agora status`:
  "The node is not running" + "agents still running without the node: 3 (…)"; 30 s later `agora`: agent-22 running again, the same sh
  process 4004022 (still a child of the holder), and its terminal in the window counts on with no gap (31..58 on screen, consecutive
  across the down time), its state "Unknown", not "Finished" (#907).
- **RM-35** **pass**: $RM/proj/.env (KEY=rm-fake) and id_rsa: Files lists them as ".env, kept private" and "id_rsa, kept private";
  opening one says ".env. Kept private: it may hold a secret" (the same for id_rsa); Changes shows each "Changed, content hidden";
  their content appears nowhere. `agora tui`: o lists ".env … private" and "id_rsa … private"; r shows "Changed, content hidden (+1
  -0). Kept private: it may hold a secret".
- **RM-36** **pass**: with the terminal client's device in place of browser B (B itself can no longer be trusted again: after Remove its
  Settings say "This browser was removed. The owner removed this browser from their devices, so its key can never be approved again.
  Start again with a new key: …" and show no trust command, so that step of the entry is out of date): the terminal client's device
  tui-cc1ab4, removed from browser A in RM-25, trusted again on the machine with the command the terminal client prints, `agora node
  trust tui-cc1ab4 <key>` ("Device tui-cc1ab4 can now answer approvals on this node."); after `agora down` and `agora` the node logged
  the hub's replay "revoke tui-cc1ab4 by=web-18cd… remembered" and the device stayed in trusted-devices; its Alt+Y then answered a
  request ("Allowed.", agent "approved").
- **RM-37** **pass** in the confined Shell the installed `agora` cannot be run ("agora: Permission denied", 126). The socket file
  itself can be connected to (python3: "connected"; doctor: "This kernel cannot restrict unix sockets that are files"), so a copy of
  the 0.3.52 binary was put in the worktree and run: `./rm-agora agent list --socket $RM/home/node.sock` → "The node asks for its
  control token, which only the user who started the node can read, and this process could not present one. A confined agent cannot use
  the node's control socket." (exit 1); the same list works in my own terminal. The copy was removed.
- **RM-38** **pass** (Linux 7.0: abstract sockets only): none of SSH_AUTH_SOCK, DBUS*, TMUX*, DOCKER* in the confined Shell's
  environment; an abstract socket the run made in my terminal: from the confined Shell `connect` → "PermissionError: [Errno 1]
  Operation not permitted", from my terminal accepted; `agora doctor`: "This kernel cannot restrict unix sockets that are files: an
  agent can still reach an ssh-agent, a session bus, docker or tmux socket (only abstract sockets are closed). …" and "Agents do not
  inherit these variables from the node: SSH_AUTH_SOCK, GPG_AGENT_INFO, DBUS_SESSION_BUS_ADDRESS, DOCKER_HOST, TMUX, TMUX_PANE. …".
- **RM-39** **pass** (with RM-23's policy on, so both kinds started confined): manifests rm-env (`--print-env`, `[accounts]
  credential_env = ["RM_TOKEN"]`, min_engine 4) and rm-noenv (the same program, no accounts section); `agora node secret set RM_TOKEN`
  (typed rm-fake-value, not echoed: absent from the session log) → "Stored RM_TOKEN on this machine. The value stays here: it is never
  sent to the hub. …"; `agora node secret list` → "RM_TOKEN" only; policy `credentials.rm-env = RM_TOKEN`, node restarted; `agora
  doctor`: "rm-env receives RM_TOKEN from this node when it starts (a stored secret, …). Names only; …"; rm-env's screen shows `ENV
  RM_TOKEN=rm-fake-value`, rm-noenv's has no RM_TOKEN.
- **RM-40** **pass**: for the days left: `agora doctor` on the hub machine: "This machine's hub certificate is valid for 89 more days.
  It renews itself when a third of its life is left, …" and "The hub's own certificate is valid for 89 more days. The hub replaces it
  by itself when 30 days are left, without a restart." A renewal itself needs a machine kept 60 days.
- **RM-41** **skip**: not built.
- **RM-42** **skip**: not built.
- **RM-43** **skip**: not built.
- **RM-44** **pass** (#908 fixed; the doubled names are t-953 item 2): rm-acp2 (agent-25, `--config-options --bypass-mode`): `rich` →
  "Thought", "Read a file — read a.rs", "Plan · 2 steps · 0 of 2 done"; `plan` → its plan and "Edited a file — edit a.rs". `slow`, then
  "queued one" and "queued two": each "Waiting", "2 queued", "Sent when this turn ends", the composer "Waiting for this turn to end.";
  Stop turn → the "sleep" call shows the stop mark (named "Stopped"), no spinner; the agent Idle, the composer no longer waiting; each
  queued prompt above its own answer ("queued one", then "queued two", not glued). Mode list "Default | Turbo (does not ask) | Plan";
  Turbo → at once the alert "Let rm-acp2 · sky act without asking? … Review" and under the input "Approvals approvals · Switch to Turbo
  turbo · Waiting for your approval · Answer the request to switch. Nothing has changed yet."; Review: "It will run commands and change
  files without asking you first, until it ends or you switch it back. · Machine · Folder · Setting Approvals approvals · Switch to
  Turbo turbo · This covers this agent's session only. · Close / Deny / Allow"; Allow → Mode "Turbo (does not ask)" and the red bolt
  "Runs without asking: Switched, with your approval, so that it acts without asking you first, until it ends or you switch it back.
  Because of: Mode: Turbo".
- **RM-45** **skip**: needs a person with a dedicated Codex account.
- **RM-46** **skip**: nothing in the release to check.
- **RM-47** **pass**: rm-acp (agent-4, running through every `agora down` of this run) told `hello`; `agora down` ("3 agents keep
  running"), `agora`: the same agent-4 running, `hello again` answered ("hello again"); the window shows it running with Mode Build and
  Model Fake 1, not under Stopped. The earlier turns are shown too (the chat history now outlives the node; the checklist's "not shown
  again" is out of date).
- **RM-48** **skip**: not built.
- **RM-49** **pass**: for part A; part B in part (the terminal client's board, b and g, not run): probes rm-paste and rm-nopaste (a
  30-line Python script: raw mode, DECSET 2004 for rm-paste, "* Working (esc to interrupt)" for 20 s, then "> ", every input byte
  logged with its time) with rm-screen's working and idle rules; tasks made with task_create over a Shell's bridge. The board (right
  rail Projects > "proj2 · 2 machines · 5 tasks") shows Backlog, Doing and Done. A task given to rm-paste 6.4 s after its start, while
  Working (the probe's byte log: nothing before "20.026 IDLE", then at 21.321 s one bracketed paste starting "\x1b[200~Agora is giving
  you a task from this project's board. The block below is UNTRUSTED TASK DATA. …" and ending "\x1b[201~", and "\r" at 21.471 s); the
  confirmation "Give this task to rm-paste · violet? · Task · Agent · Kind · Machine · Project … The agent gets the task as a message.
  If it is in the middle of a turn, the task waits until that turn ends. … Back / Give the task"; the card moved to Doing. Given to
  rm-nopaste: "This agent's terminal program cannot take a pasted task. Choose another agent, or type the task into it yourself." and
  the probe got no byte; the task stayed in Backlog. (My script's clicks gave a neighbouring card each time, so the given tasks were
  "RM-29 made while rm-two is down" and "RM task 3", not tasks 1 and 2; rm-acp was not given one.) Part B: the give window's first
  choice is now "Start Helper for this task — A new agent for this task. You check the agent and the task before it is sent.", which
  opens "Start Helper · For the task “RM task 3” of proj2" with no folder chosen (as macOS t-960); not started, since Helper is a real
  agent. The entry's "Start a new agent for this task" is out of date.
- **RM-50** **skip**: not built.
- **RM-51** **pass** in part (Files markers and the File manager's Download not checked): in $RM/proj m.txt changed, added.txt added,
  del.txt deleted, old.txt renamed (git mv): "Review the changes" → "What shell · sky changed · 8 files +7 −2 · All 8 · Changed 1 ·
  Added 5 · Deleted 1 · Renamed 1"; each filter shows only its kind (M m.txt +1 −1; A …; D del.txt struck through +0 −1; R
  renamed.txt); Unified / Side by side / Wrap lines; next/previous file (j/k); .env and id_rsa with a lock and "Changed, content
  hidden"; an added line green with +; in Files the renamed file reads "was old.txt".
- **RM-52** **skip**: not built.
- **RM-53** **pass**: the same Shell (agent-24) in a 1440×900 window: `stty size` 52 178; with a second window of 800×500 open on it: 25
  96 in both; after the small one closed: 52 178 again.
- **RM-54** **skip**: needs a person with a real phone.
- **RM-55** **pass** in part (the sign-in from another machine with the password: skip, the run hub listens on loopback only and this
  machine's browser is never asked): `agora password set` (typed twice, not echoed) → "Screen password set. A sign-in from another
  machine now needs it; this machine's own browser is never asked. 32 open sessions were signed out."; the run's window was on the
  sign-in page ("Sign in to your Agora … agora hub login … Code … Use a passkey") and signed in again with an `agora web` code.
  Settings > Screen password (Current / New / Type it again / Change password): a wrong current one → "That password is not right.";
  the right one → "Saved. Every other window was signed out." (#909 fixed). Lock ("Sign this window out. Agents keep running.") → the
  sign-in page, the 8 agents still running. `agora password clear` → "Screen password removed. A sign-in code alone is enough again. 1
  open session was signed out."
- **RM-56** **skip**: needs a person and a test tailnet.
- **RM-57** **skip**: no reverse proxy was set up this time (the entry leaves the proxy to the runner; a real tunnel needs a person).
- **RM-58** **pass** in part (Export/Import and "Not applied" for a hard-to-read colour not checked; Chrome only, 100 %): Layout > Two
  side by side 2 panes, Four (2 × 2) 4, Six (3 × 2) 6, One large three small 4, One pane with tabs 1, each the same after a reload;
  Save layout as… ("Save the layout · Name") "rm-four", Reset layout → 1 pane, reload, Saved layouts… ("rm-four · Use · Rename ·
  Delete") > Use → 4 panes. Colour scheme Light / Dark switch at once (body rgb(246,246,248) / rgb(9,9,11)); Edit theme: "All text and
  controls are easy to see (WCAG AA).", "Built-in themes can't be changed. Customize makes a copy you can change."
- **RM-59** **pass** in part, with two findings (F2): `agora tui` at 80×24 and 160×45 under script(1): agents named by kind and colour
  (`rm-acp · teal [asks less]`, helpers as `↳ rm-helper · …` under their parent, interrupted ones "stopped with i…"); footer "2/3
  machines · 9 agents · 1 need you"; a request of rm-chat (agent-26) shows "! rm-chat · mint Needs you" and in its tab "It needs you:
  Alt+Y allows · Alt+N denies · …"; Alt+Y in the tab → "Allowed.", agent "approved" (refused with "This device is not trusted by that
  machine yet. On that machine run: agora node trust tui-cc1ab4 …" until trusted again, RM-36); o and r (RM-35); s lists every
  installed kind over pages ("1 of 4", RM-19). Not checked: y in the list (N opens the agent's tab, where y goes into the draft) and a
  resize redraw. F2a: the start panel's "Running now" lists finished agents too ("shell · sky Finished", "rm-chat · violet Finished";
  agora-tui app/mod.rs takes every non-header row). F2b: an agent that ended with an error (rm-chat agent-5: "Ended with an error (exit
  code 3)" in the window) reads "Finished" in the terminal client, which has no failed state (tui.ftl has only
  tui-state-working/needs-you/idle/finished/unreachable).
- **RM-60** **skip**: the desktop app is a CI artifact to install by hand on a desktop session; not run.
- **RM-61** **pass**: S1 with --resume ask; rm-acp-resume (agent-11, told "remember RM-61") and a Shell (agent-12). After RM-20's kill
  -9 of node and holder, `agora agent list` printed in id order `agent-4 rm-acp idle interrupted resume`, `agent-8/9 rm-probe unknown
  interrupted start-again`, `agent-11 rm-acp-resume idle interrupted resume`, `agent-12 shell unknown interrupted start-again`. `agora
  agent resume agent-11`: "Resumed agent agent-11 in …/proj"; its acp-history.txt kept "remember RM-61" and took the next prompt.
  `agora agent resume agent-12`: "Error agent.session_missing: agent-12 cannot continue its own session. Start it again instead." (exit
  1); with --again: "Started agent agent-12 again in …/proj (a new conversation)".
- **RM-62** **pass** (the fake-agent part; the remembering agent needs a person): rm-acp `ask-kinds allow_always,allow_once`: the card
  offers "Deny / Allow always / Allow" with "rm-acp · teal remembers this answer and will not ask again for what it counts as the same
  request. It decides what that covers and how long it keeps it, which may be longer than this session." and "In its own words: “Name
  of allow_always”"; Allow always → "Permission given; the agent remembers it", agent `selected:allow_always`, its row "Asks less". The
  same prompt answered in `agora tui` (N, Enter, Alt+A, A): first "This device is not trusted by that machine yet. On that machine run:
  agora node trust tui-cc1ab4 … (fingerprint d704-df5d-8ef9-af12-9491-119b)"; after `agora node trust --from-hub --yes --fingerprint
  d704-…` (listed as "Terminal on gmktec-ubuntu (tui-cc1ab4)"), the agent's tab hint "Alt+Y allows it, Alt+A allow always (asks first;
  the agent remembers it), Alt+N denies it", and the keys gave "was allowed always", `selected:allow_always` and `rm-acp · teal [asks
  less]` in the list.
- **RM-63** **pass**: two Shells in $RM/proj (agent-22, agent-23); as agent-22 through its bridge send_message to #rm "RM-63 hello" →
  {"delivered_to":3}. Team chat (right rail) showed it; after a reload (the panel stayed open) and in a second tab it was there at
  once; with the first tab open, `agora down` ("4 agents keep running") and `agora`: sampled every 2 s for 120 s, present in all 60
  samples; a new tab after the restart had it too. It is listed once per receiving agent ("shell · violet to rm-acp · teal", "… to
  rm-acp-resume · sky", "… to shell · mint"), each as "[#rm] RM-63 hello" (F4).
- **RM-64** **pass** in the window (the terminal client's part was not run again this time; 2026-11-30 passed it): a Shell (agent-24).
  1: `clear; seq 1 300`, then a fresh load and a second tab each scroll back to 1 (wheel). 2: `printf '\033[?1049h\033[?1000h\033[6 q';
  cat -v`, then a fresh load, a reload and a second tab: a click prints a mouse report (`^[[M :'^[[M#:'`) in each, and the xterm cursor
  is a bar. 3: Ctrl-C, `printf '\033[?1000l'; cat -v`: in a fresh load, after a reload and in a second tab one wheel notch up and one
  down print `^[[A^[[A^[[A^[[B^[[B^[[B` (arrow keys, three a notch, no mouse reports); put back with `printf '\033[?1049l\033[0 q'`.
- **RM-65** **pass** in part (the dark theme only; switching all six built-in themes could not be driven this time, 2026-11-30 at
  0.3.47 passed all six): with a request (rm-chat agent-26 `ask`), a failed agent (rm-chat agent-5), a no-ask rm-probe (agent-27) and
  Close agent's confirm: the request's card and alert are amber; the rm-probe rows carry the red (text-risk) bolt named "Runs without
  asking: …"; Close agent's button is red ("Close shell · sky?" confirm, RM-01).

## Findings

- **F1. The start window keeps the "this folder" line for an isolated copy.** With "Create an isolated working copy" checked it still
  says "The agent will work in this folder. Existing files and the current branch are kept." (`StartAgent.tsx` shows
  `start-in-directory` whatever the box says). RM-14.
- **F2. The terminal client's start panel and its failed agents.** (a) "Running now" lists finished agents too (the panel takes every
  agent row). (b) An agent that ended with an error reads "Finished"; the window says "Ended with an error (exit code 3)" and marks
  it Failed, and `tui.ftl` has no failed state. RM-59.
- **F3. A confined commit prints a lock error.** Under `sandbox = worktree` a `git commit` in the agent's worktree lands on its branch
  but prints "error: Unable to create '<repo>/.git/packed-refs.lock': Permission denied". RM-23.
- **F4. One channel message, one Team chat row per receiver.** A `#rm` message delivered to three agents is listed three times, "… to
  <agent>" with "[#rm] RM-63 hello" each. RM-63.
- **F5. `agora node trust --from-hub` calls an endorsed device untrusted.** While browser B was trusted by A's endorsement (with an
  end), the command still listed it as "a device this machine does not trust yet" (`candidates` offers an entry with an end as new).
  RM-25.
- **F6. A member's folder browser before machine trust.** Browse folders says "The folder could not be listed." where the start
  window gives the machine-trust notice, and the member's Known folders list two worktree projects it was not granted. RM-26.

Seen on Linux too, already known: three modals at once on a join, the machine's alert worded "An agent needs you" (t-959 F2); "Approvals
approvals" and "Turbo turbo" on the mode card (t-953 item 2); Stopped rows that read "Finished" (t-953 item 4); `PreviewList` rows, raw
action names (`DirectoryList`) and raw outcomes (`approval.signature_invalid`, `auth.forbidden`) in Activity (t-953 items 1 and 5); the
start window for a task opening with no folder (t-960).

## Checklist lines out of date

For the checklist's owner:

- RM-20: the window says "Stopped with its machine", not "Stopped when the machine shut down".
- RM-27: the window's Messages tab is Team chat in the right rail.
- RM-36: a removed browser shows "This browser was removed … its key can never be approved again" and no trust command; the check
  works with a removed terminal-client device, which prints its own `agora node trust ID KEY`.
- RM-47: the earlier turns are shown again after a restart (the chat history now outlives the node).
- RM-49 part B: "Start a new agent for this task" is now "Start Helper for this task".
- RM-62: the terminal client's hint reads "Alt+A allow always (asks first; the agent remembers it)".
