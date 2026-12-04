# Real-machine run on macOS, 2026-12-03 (roadmap M1.1, t-937)

The macOS run of [the real-machine checklist](real-machine-checklist.md), RM-01 to RM-65, at Agora **0.3.52**. The run began at
0.3.51 (RM-01, RM-03 to RM-06 and RM-11 to RM-13); 0.3.52 was published during it, so the run's copy was updated in place (RM-10) and
those entries were run again at 0.3.52. Every result below is from 0.3.52. It was run by an agent session (Claude Code) on the macOS
machine, which also runs its own Agora node. Every step used disposable homes inside the run folder and the run's own hub on
loopback, and stopped only processes the run had started (checked by process id and command line first). The machine's own node, its
holder, its agents and its login service were not touched; no OS permission was changed.

- **Agora:** 0.3.51 (a copy of the installed binary) updated to 0.3.52 with `agora update --version 0.3.52 --release-key
  docs/security/release-key.pub` (sha256 `39f6eb35…`, the published file); `agora-fake-agent` built from the `v0.3.52` tag (release
  profile).
- **Machine:** Apple M4, macOS 27.2.1. Shells are `/bin/sh` (`sh-3.2`) and the user's zsh.
- **Browser:** Google Chrome 158 headless, driven by Playwright, CSS 1440×900 at 100 %, its own profile (A), trusted with `agora node
  trust --from-hub --yes --fingerprint` (S4); a second profile (B) for RM-24, RM-25 and RM-36. Safari and Firefox were not run.
  **Terminal client:** `agora tui` in a pseudo-terminal driven by a script (80×24, 200×42 and 80×6).
- **Run folder:** `$RM` = `~/agora-rm-20261203T184137-fn57` (deleted after the run): run hub on 127.0.0.1:7443 (S1: hub and node, no
  other machines, no login start), S3's `rm-two` (home `$RM/two`, project `$RM/proj2`, a clone of `$RM/proj`), RM-06's fresh homes, a
  metrics hub for RM-31, RM-07's joiners and RM-08's SSH target. Manifests (S2): `shell`, `rm-screen`, `rm-acp`, `rm-acp-resume`,
  `rm-acp2`, `rm-chat`, `rm-probe`, `rm-helper`, `rm-missing`, `rm-env` and `rm-noenv` (RM-39), `rm-paste` and `rm-nopaste` (RM-49).
  No confined agent was started (#900).
- **Local Network:** this machine's `agora` has no Local Network permission (since the 0.3.50 update; t-818), so the LAN parts
  (RM-07's discovery, RM-55's remote sign-in, RM-60) could not run. Loopback parts were run instead.
- **Result:** 42 pass (several in part, said where), 0 fail, 23 skip. One finding of this run is already fixed on `main` (the resume
  divider, below); the others are in "Findings and observations". Out-of-date checklist lines are listed at the end for the
  checklist's owner.

## Results

- **RM-01** **pass**: Start an agent > ersins-macbook-air > `$RM/proj` > Use this folder > Shell > Start: echo in 147 ms, `pwd` =
  `$RM/proj`; `echo hello > a2.txt`, `git status` lists it; Files lists it with "A"; Changes "2 files changed"; Actions > Close agent
  → the closed card "Left behind · 2 files changed · Review the changes". A tab-indented line is redrawn at the wrong column after a
  repaint (F4).
- **RM-02** **skip**: Windows only.
- **RM-03** **pass**: `rm-two` (S3) online beside the hub's machine; Fleet "2 of 2 machines online", agents grouped per machine, "Same
  project · 2 machines"; Machines writes each machine's system and version ("rm-two macOS · 0.3.52 · …"); typing works in a Shell on
  each machine. `rm-two`, forgotten in RM-05, came back with its old enrollment, as the Forget dialog says.
- **RM-04** **pass**: `rm-two`'s node frozen with `kill -STOP` for 60 s: "rm-two offline · 25 sec" 21 s after the freeze (25 s after
  its last frame); online 1 s after `kill -CONT`; its Shell answers.
- **RM-05** **pass** (the 24-hour "old" section: skip, no machine is that old): `forget rm-two` while online: "Nothing was forgotten:
  this terminal cannot answer. Run it in a terminal, or add --yes." and with `--yes` "rm-two was not forgotten (node.online)";
  offline, Machines > rm-two "Offline · last seen 6 seconds ago … Forget…" → "Forget rm-two? It and its finished agents leave every
  window. Its history and usage stay. If it connects again, it comes back." (Keep / Forget rm-two) → gone from the window and `hub
  machines`; `forget --old`: "No machine is old: every machine was seen in the last 24 hours."
- **RM-06** **pass** (the `agora service` part: skip, this machine has its own `agora-node` login service): a fresh home, `agora --ui
  tui`: the first question once; `1`; `n` to other machines; `n` to "Bring agents back by themselves after a restart?" → "Agents will
  not come back by themselves after a restart; the window offers to bring each one back. …"; `n` to the login question; the terminal
  client opened signed in; hub 0.3.52 on 127.0.0.1:7444 (the next free port). The node killed with `kill -9`: back within 40 s,
  "restarted once in the last 10 minutes; the last crash: signal 9, less than a minute ago". `agora down` left nothing of that home.
- **RM-07** **pass** in part (loopback; discovery and a second real machine: skip, no Local Network permission): `agora pair open`
  says the hub listens on this computer only, how to let other machines reach it, "Another Agora on this same computer can join now:
  run `agora join 127.0.0.1:7443` there. …" and the fingerprint. `agora join 127.0.0.1:7443 --id rm-join` from a new home: "Number
  657-673. Approve this machine on the hub …"; the hub: "New machine "rm-join" (macos, 127.0.0.1) wants to join. Number 657-673. …
  Approve it? [y/N]"; `n` → "Denied. Nothing was given to that machine." / "The owner said no. Nothing was saved."; again, `y` →
  "Approved. "rm-join" is joining." and "Your hub is closed to new machines again."; the joiner "Joined. This machine is "rm-join". The
  hub's certificate authority fingerprint (SHA-256) is 80:AC:49:40:…", then the hub's devices to trust (the removed browser B is not
  among them); `pair status` "Closed to new machines."; its node started → "rm-join · online". Answered in the window (`rm-join2`,
  `rm-join3`): "A new machine wants to join · Name · System macOS · Address 127.0.0.1 · Runs out in 4 min · Number … · Deny / Numbers
  match…" → "Do the two numbers match exactly? Go back / Yes, the numbers match" → joined; the `pair open` that was asking printed
  "Answered in a window: "rm-join3" was approved and is joining." (#942 fixed). `agora join` with no address says macOS did not let it
  search the local network, where to allow it, and to give the hub's address instead: right for this machine. Not run: a join by an
  address the certificate does not name (every loopback name, `localhost` and `127.0.0.1`, is in the run hub's certificate).
- **RM-08** **pass** in part (macOS as hub and as target; the real launchd load: skip): a private `sshd` on 127.0.0.1:2222 run as
  the user (throwaway host and client keys, `UsePAM no`, `SetEnv HOME=$RM/sshhome` and a `PATH` whose `launchctl` is a stand-in that
  only logs), the hub's `ssh` through `AGORA_SSH` = a wrapper with its own config and known_hosts (`~/.ssh` untouched). `hub ssh add
  rm-ssh rmssh` → "Restart the hub to open its tunnel …"; the hub restarted → ssh-status "rm-ssh up". With a different key pinned in
  `<hub dir>/release-key`: "1/4 Checking the machine… 2/4 Getting and checking the release binary… Stopped at step "binary" on rm-ssh:
  update.signature Already done: check. Nothing was rolled back.", the target unchanged. With the project's key: 4/4, "Done: rm-ssh is
  enrolled and its node runs as a launchd user service. Approvals there still need you to trust a device on rm-ssh …"; the binary is
  the release's (same sha256); the plist `~/Library/LaunchAgents/dev.agora.node.plist` runs `$HOME/.local/bin/agora node run`; the
  stand-in got `launchctl unload` and `launchctl load -w` (no real launchd job: the run installs no login service). The node started
  by hand from an ssh session: "rm-ssh · online", Machines "rm-ssh macOS · 0.3.52 · heard now · Online"; Start > rm-ssh first says
  rm-ssh has to trust this browser; `node trust --from-hub` there lists A and the terminal client (not the removed B); after trusting
  A, a Shell started on rm-ssh and echoed (`$HOME` = the scratch home). The tunnel's `ssh` killed: the hub opened a new one within
  5 s, the node linked again through it, rm-ssh stayed online.
- **RM-09** **skip**: not built.
- **RM-10** **pass**: on a copy, `update --check --release-key …`: "Agora 0.3.52 is available (this is 0.3.51). …"; `--version
  0.3.52`: "Updated to Agora 0.3.52. Running agents keep going; restart the node to use the new version." with the macOS Local Network
  note; back to 0.3.51 and forward again by name; `--check` then "Agora 0.3.52 is the newest release."; sha256 = the release's; the
  machine's own binary unchanged. After `agora down --agents` and `agora` the run was on 0.3.52 with the browser's trust kept.
- **RM-11** **pass** (fake agent; real agents need a person): `rm-screen` from the window: Working → Needs you at 15.6 s → Idle at
  36.4 s of watching; the badge's title "Why is this shown? Read from what is on the agent's screen."
- **RM-12** **pass** (fake ACP agent): a chat, no terminal; `plan`: the plan and the edit of `a.rs` (+1 −1); `ask` → a floating card
  (Later / Review) → the inline request "wants to run a command · run_command · ls · Full request · Deny / Allow" → Allow → "Permission
  given … Agent: allowed"; `hello` echoed. The hub-record card covers the inline Allow (F2).
- **RM-13** **pass** (the registry part: skip, no default registry): `rm-chat`: `ask` approved; `cwd` = `$RM/proj`; each `crash`:
  "Something went wrong: The agent stopped unexpectedly. Agora is starting it again (attempt N); …" for N = 1…5, then "The agent
  stopped unexpectedly again after 5 restarts (last exit code 3), so Agora stopped starting it again. …", the badge "Ended with an
  error (exit code 3)", and the input box stays off after a reload. A prompt sent during a restart is refused (F3).
- **RM-14** **pass**: a plain start runs in `$RM/proj` on `main`; "Create an isolated working copy" runs in
  `$AGORA_HOME/worktrees/shell-…` on `agent/shell-…`; after Close agent both the folder and the branch stay. The shared-folder mark is
  an icon beside "main". A narrowed pane draws mangled lines (F4).
- **RM-15** **pass**: `rm-probe` with "Don't ask": the dialog asks at once ("Let the agent act without asking? … Start without asking /
  Keep asking"), Start stays off until answered; the probe's arguments end with `--fake-skip-permissions`; the row says "Runs without
  asking". Without it, no such argument.
- **RM-16** **pass**: Model m1, Effort high: "will start with Model: m1, Effort: high."; the probe gets `--fake-model m1 --fake-effort
  high`. From an agent (`agent_start` with a model): the card "asks to start a rm-probe agent … Model m1 … Only this one can be allowed:
  a start with its own model or effort is always asked."
- **RM-17** **skip**: not built.
- **RM-18** **pass** in part: `agora doctor` lists each kind, where its program is found and who installed it. The install from the
  release page needs a person (done in t-620).
- **RM-19** **pass**: `rm-missing` (program `rm-no-such-program`): `agent kinds` "missing"; `agent start` → "Error
  agent.program_missing: rm-missing did not start: this machine cannot find rm-no-such-program in its PATH…" (exit 1); the start window
  "rm-missing · Terminal · not installed"; Settings > Agents, its card opened: "This machine cannot find rm-no-such-program in its
  PATH."; the terminal client's `s`: "Not found on this machine: rm-missing (`rm-no-such-program`)…".
- **RM-20** **pass** (with F1, fixed on `main`): the run's supervisor, node and holder killed with `kill -9`; `agora --resume ask`:
  the agents under "Stopped" with Resume (ACP kinds) or Start again (terminals); rm-acp's pane "It was running when its machine stopped.
  Resume continues its conversation in the same folder."; Resume → running again in `$RM/proj`. `agora down` → "3 agents keep
  running. …"; `--resume auto` brought the interrupted rm-acp back by itself; after a second kill within 10 minutes it was left
  interrupted (ADR-0062 cooldown). The resumed chat drew its divider as an error (F1).
- **RM-61** **pass**: `agora agent list` after the kill: interrupted agents in id order, `interrupted` with `resume` or `start-again`;
  `agent resume agent-22` → "Resumed agent agent-22 in …"; on a Shell → "Error agent.session_missing: agent-23 cannot continue its own
  session. Start it again instead." (exit 1); `--again` → "Started agent agent-23 again in … (a new conversation)".
- **RM-21** **pass**: an `rm-screen` start from `rm-acp`: "Only this one can be allowed: this kind runs any program it is given, …";
  Allow starts it, Deny starts nothing. `rm-helper`: "Only this one / More like this" with "Up to 3 rm-helper agents in this folder
  while rm-acp · teal runs, without asking again"; More like this + Allow, then a second start with no card; Home "Can still start 1
  rm-helper without asking in … Revoke" → Revoke → the next start asks again; a fourth at once → `mesh.helper_limit`. Home shows
  "rm-helper · rose started by rm-acp · teal". (The fake agent keeps a denied call open, so "the agent is told" was not seen.)
- **RM-22** **skip**: not built.
- **RM-23** **skip**: only in a disposable OS account or VM (#900).
- **RM-24** **pass**: browser B (not trusted on rm-two): Start > rm-two > Shell → "rm-two has to trust this browser once before it
  starts agents from it, so that the hub alone can never run programs there. …" with the command and "Ask another device to approve";
  nothing started. After trust on rm-two: `rm-chat` started there from B, `ask` → Allow → "approved"; Activity (A) records each
  action with "owner session …".
- **RM-62** **pass** (fake-agent part): `ask-kinds allow_always,allow_once` → "Deny / Allow always / Allow" with "rm-acp · teal
  remembers this answer and will not ask again for what it counts as the same request. …"; Allow always → `selected:allow_always`,
  "Asks less". The terminal client: Alt+A → "A allows it always (the agent remembers it)" → `allow_always`, the row "[asks less]". A
  terminal client the machine does not trust says so on its bottom line ("This device is not trusted by that machine yet. …").
- **RM-25** **pass**: B signed in with a code; This device "Not trusted yet", its fingerprint; "Ask another device to approve" → A's
  Home "Chrome · macOS · 719a asks to be trusted" with the same fingerprint and the machines → Approve → B "Trusted on 1 machine",
  starts a Shell with no command typed. A: Your other devices > Remove → B "Not trusted yet", its start refused.
- **RM-26** **skip**: needs a second person.
- **RM-27** **pass**: from agent-24 (this machine) to rm-two/agent-4 and back: each arrives once, with the sender's machine in its
  provenance; Team chat lists both, each tagged with the other machine. rm-two stopped → a send to it gets `delivery_failed`
  "node.offline" with `reply_to` = the sent message, within 1 s.
- **RM-63** **pass**: a `send_message` to `#rm` shows in Team chat, after a reload, in a second tab, and, after `agora down` and
  `agora`, in the first tab once it reconnected; nothing was sent twice.
- **RM-28** **skip**: not built.
- **RM-29** **pass**: `proj2` is a clone of `proj` (the same project). A task created on this machine, claimed from rm-two (`ok`),
  refused from here (`task.not_open`); a lease from here, refused from rm-two (`lease.held` naming the holder). With rm-two stopped a
  new task was made; started again, its Shell's `task_list` shows the claim and the new task.
- **RM-30** **pass** (step 1, the only one built): one `agora mesh stdio` bridge answered `workspace_status` before and right after
  `agora down` and `agora` (a new node process), with no `mesh.unavailable`.
- **RM-31** **pass**: a hub with `--metrics` on 127.0.0.1:17450: the token shown once; `/api/metrics` answers Prometheus text; the
  same token on `/api/audit` → 401; after revoke → 401.
- **RM-32** **skip**: Windows only.
- **RM-33** **skip**: only in a disposable OS account or VM (#900).
- **RM-34** **pass**: a Shell writing a counter; `agora down` → "3 agents keep running. …"; `agora status` while down: "agents still
  running without the node: 3"; 30 s later `agora` → the same holder and `sh` process, the count with no gap, the live terminal in the
  window and the terminal client.
- **RM-35** **pass**: `.env` and `id_rsa` in the project: Files ".env, kept private", "id_rsa, kept private" (the rows cannot be opened;
  their tooltip "Kept private: it may hold a secret"); Changes "Changed, content hidden"; the terminal client's `o` and `r` the same;
  the content was never shown.
- **RM-36** **pass**: after Remove, B's Settings says "This browser was removed. The owner removed this browser from their devices, so
  its key can never be approved again. Start again with a new key." `agora node trust <B's id> <B's old key>` on the machine still
  trusts it, and it stays trusted after `agora down` and `agora` (the replayed revocation does not undo it; `device-trust.log`: "revoke
  … remembered", "endorse … device.revoked"). The window's "never" is then untrue (in follow-ups, by design for now).
- **RM-37** **skip**: only in a disposable OS account or VM (#900).
- **RM-38** **skip**: only in a disposable OS account or VM (#900).
- **RM-39** **pass** (unconfined): `node secret set RM_TOKEN` (typed, not shown) → "Stored RM_TOKEN on this machine. The value stays
  here: it is never sent to the hub. …"; with `credentials.rm-env = RM_TOKEN` in the policy, `rm-env` sees `RM_TOKEN`, `rm-noenv` does
  not; `node secret list` names it only; doctor: "rm-env receives RM_TOKEN from this node when it starts …". A terminal agent's `PWD`
  is the node's (F6).
- **RM-40** **pass** for the days left (renewal needs 60 days): the hub machine and the joined `rm-two`: "This machine's hub certificate
  is valid for 89 more days. It renews itself …"; "The hub's own certificate is valid for 89 more days. …".
- **RM-41** **skip**: not built.
- **RM-42** **skip**: not built (schema only).
- **RM-43** **skip**: not built.
- **RM-44** **pass**: `rm-acp2`: thinking, a tool ("Read a file — read a.rs"), the plan with steps done; prompts queued during a slow
  turn show "Waiting" and "Sent when this turn ends"; Stop turn marks the call "Stopped"; the queued prompts are answered in order,
  each above its own answer (#908 fixed on macOS). Mode Plan → Turbo → a card at once; Mode "Waiting for your approval … Nothing has
  changed yet."; after Allow, "Turbo (does not ask)" and the red bolt "Runs without asking: Switched, with your approval, …".
- **RM-45** **skip**: needs a person (plan limits of subscription agents).
- **RM-46** **skip**: nothing to check in the release.
- **RM-47** **pass**: `rm-acp-resume` answered; `agora down` + `agora` → the same ACP processes, Idle, not under Stopped, mode and
  model kept; the next prompt answered, no new divider and no repeated turns.
- **RM-48** **skip**: not built.
- **RM-49** **pass**: part A: `rm-paste` given "RM task 1" 6.0 s after its start ("Give this task to …? Task / Agent / Kind / Machine /
  Project" → "Sent to rm-paste · mint. It waits until the agent's current turn ends."); its log: no byte before its idle line (20.055
  s), then one bracketed paste at 20.981 s (`ESC [200~` … `ESC [201~`, read as 1022 + 117 bytes: macOS hands a pseudo-terminal's
  input over in pieces of about 1 KB) and `\r` at 21.277 s. "RM task 2" → `rm-acp` ("Sent to rm-acp · teal. Done"); `rm-nopaste` →
  "This agent's terminal program cannot take a pasted task. Choose another agent, or type the task into it yourself." The cards
  moved to Doing with their agent. Part B: "RM task 3" > Give to an agent > "A new agent for this task" → the start window, then the
  confirmation for the new agent → given. In the terminal client: `b` shows Backlog, Doing and Done; `g` on "RM task 4", `rm-acp`,
  Enter shows the confirmation; twelve Enters at once gave nothing; one `g` → "Sent to rm-acp · teal 10." and the task moved to Doing.
  At 80×6: "This terminal is too small to show the whole confirmation, so the task cannot be given here. Make the window larger, or
  press n or Esc to go back", and `g` gives nothing. Two agents share one name in the give list (F7); the project shows as "proj2" (F8).
- **RM-50** **skip**: not built.
- **RM-51** **pass** in part: keep/del/ren/new files changed and committed as the entry says: Changes "All 9 / Changed 1 / Added 6 /
  Deleted 1 / Renamed 1", Unified / Side by side, Wrap lines, "j k next and previous file"; "M keep.txt +2 −2" with the right line
  numbers, red and green tints; "R renamed.txt was ren.txt … Only the name or the permissions …"; "D del.txt +0 −12". Files: the
  name filter, the line marks ("Changed since the last commit", …), "Find in the file", "Copy the whole file". Not done: clicking Side
  by side in a crowded layout, the file manager's Download. The per-file counts overflow a narrow pane (F5).
- **RM-52** **skip**: not built.
- **RM-53** **pass**: one Shell open in a 1440×900 and a 700×450 page: `stty size` 22 84 while both are open, 52 178 after the small
  one closes.
- **RM-54** **skip**: needs a real phone.
- **RM-55** **pass** in part (the sign-in from another machine: skip, the run hub is on loopback and this machine has no Local Network
  permission): `agora password set` (a throwaway password) → "Screen password set. A sign-in from another machine now needs it; this
  machine's own browser is never asked. 37 open sessions were signed out."; the run's window was signed out, and at `localhost` it
  asked for the code only. Settings > Screen password ("Set"): a wrong current password → "That password is not right."; two new ones
  that differ → "The two passwords do not match."; right → "Saved. Every other window was signed out.", this window stayed signed in;
  Lock → the sign-in page while the agents kept running; `agora password clear` → "Screen password removed. … 1 open session was
  signed out." (#909 fixed on macOS.)
- **RM-56** **skip**: needs a test tailnet.
- **RM-57** **skip**: not run (needs a proxy set up for it).
- **RM-58** **pass** (Chrome only; Safari and Firefox: skip): the Layout presets (one pane with tabs, two side by side, two above each
  other, four, six, one large and three small) each keep their pane count after a reload; Save layout as… → Saved layouts… → Use
  restores it; Reset layout → one pane; Colour scheme System / Dark / Light; Edit theme: "All text and controls are easy to see (WCAG
  AA)."; a custom theme with unreadable text → "Readability Not applied: some text would be hard to read."
- **RM-65** **pass**: Home in all six built-in themes with an agent asking, a "Don't ask" agent, a failed agent and Close agent's
  confirm: amber only on Needs you; the no-ask agent's red bolt; "Close agent" red and "Keep it running" neutral; change counts and
  versions neutral; text readable in each.
- **RM-59** **pass**: `agora tui` at 80×24 and 200×42: agents by kind and colour, "! rm-chat · sky Needs you", the footer "2/2 machines
  · 12 agents · 1 need you"; N opens the waiting agent; `y` in the box allows; Alt+Y in the agent's tab allows (a plain `y` goes to the
  draft); a resize redraws the whole screen; `s` lists every kind in pages.
- **RM-60** **skip**: the desktop app check (t-395) runs with the maintainer, and its LAN part needs the Local Network permission.
- **RM-64** **pass** (the window; the terminal client: pass on 2026-11-30, not run again): `seq 1 300`: a reloaded window and a second
  tab scroll back to all 300 lines; with the alternate screen, mouse reporting and a bar cursor on, a late window's click sends the
  mouse report and the cursor is a bar; with mouse reporting off on the alternate screen, one wheel notch sends three arrow keys.

## Findings and observations

All were sent to agent-113 with their RM numbers.

- **F1 (fixed on `main`, 6775cd974):** after a resume, the chat's "The conversation goes on here; what is above is from before it was
  resumed." was drawn as a red error box ("Something went wrong: …") at 0.3.52 (RM-20).
- **F2:** on a hub whose record is not confirmed, the "Confirm your Agora's address" card sits at the bottom right of every page and,
  at 1440×900, covers the inline approval's Allow (RM-12). When a machine asks to join, three modals open at once: the join dialog, that
  card and the attention alert ("A new machine wants to join / An agent needs you … Later / Review"); the join dialog takes no click
  until Review or Later is pressed, and "An agent needs you" is the wrong line for a machine (RM-07).
- **F3:** a prompt sent while the node waits to restart a crashed structured agent is answered "It did not go through. Try again."
  although the input box is on (RM-13).
- **F4:** what a terminal pane shows after a repaint or a size change is not the program's screen: a tab-indented line drawn at column
  16 instead of 8 after a reload (RM-01), and mangled prompt lines in a narrowed pane (RM-14).
- **F5:** in a narrow Changes pane on Home, the per-file counts ("+1 −0") are drawn outside the pane, over the next one (RM-51).
- **F6:** a terminal agent started in `$RM/proj` gets `PWD` = the folder `agora` was started in; a shell corrects it, a program that
  reads `$PWD` does not (RM-39).
- **F7:** two running agents can have the same name ("rm-acp · teal" twice, "shell · teal" twice; seen on Windows as well); the
  window's give list and confirmation cannot tell them apart, the terminal client adds the id ("teal 10") (RM-49).
- **F8:** the project shows as "proj2" on this machine's agents too: it is named from `rm-two`'s folder, the clone (RM-49).
- **F9:** the SSH install's failure names a code, not words: "Stopped at step "binary" on rm-ssh: update.signature" (RM-08).
- **F10 (fixed on `main`, da26b72f4):** rm-acp's stopped pane says "Resume continues its conversation", but that kind cannot load a
  session, so a resume starts a new conversation (RM-20). The fix makes the chat pane say that Resume asks the agent to load its
  conversation and that an agent that cannot starts a new one; it does not change this run's observed result.
- **F11:** `agora down` leaves the hub's SSH tunnel running: after the run hub stopped, its `ssh -N … -R 127.0.0.1:17443:…` (started
  by the hub, now with parent 1) and the far side's session were still up and holding the port, until killed by hand (RM-08, found at
  the clean-up). The tunnel's `ssh` is killed only when the hub's `Dialer` is dropped (`crates/agora-hub/src/ssh.rs`, `supervise`);
  a hub ended by a signal does not get there. The next hub start then finds the far port still held (as the 2026-11-09 run saw).

## Checklist lines out of date (0.3.52)

These observations describe the checklist used for this run. Its wording was corrected on 2026-12-04, including the built
manual takeover, preview and history checks (RM-41 to RM-43); the skips recorded above remain skips, with no later run claimed here.

- RM-01: Files and Changes are in the Home layout's panes, not in the full-page agent view.
- RM-05: the Forget dialog's buttons are "Keep" and "Forget <machine>".
- RM-07: the Home card's button is "Review and decide" (the dialog then has "Numbers match…").
- RM-08: a bad signature now reads `update.signature`, not "signature invalid".
- RM-14: the shared-folder mark is an icon beside the branch, not the words "Shared folder · …".
- RM-19: Settings > Agents shows the program only once the kind's card is opened.
- RM-20: the Agents list's group is "Stopped" (as on Windows).
- RM-21: the helper choice is "Only this one / More like this", with the "Up to 3 …" line under "More like this".
- RM-27: "Messages tab … Recent messages" is now Team chat.
- RM-35: "opening one says" is the tooltip of a row that cannot be opened.
- RM-36: B's Settings no longer shows a trust command after Remove (the key came from B's earlier "Ask").
