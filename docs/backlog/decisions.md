# Decisions that wait on the maintainer

Date: 2026-12-09. One page of everything that waits on the maintainer today, gathered from the ADRs and their
amendments, [follow-ups](follow-ups.md) and the [roadmap](roadmap.md). Each line says what it is, what it blocks, the options and our
recommendation (agent-197 and agent-191 unless it says otherwise). A decision is recorded where the item lives (the ADR's status, the
follow-up or roadmap line) and its line here is removed in the same commit.

The three proposals listed here on 2026-12-09 — ADR-0146, ADR-0163 and ADR-0019 Amendment C — were Accepted the same day (the maintainer: "tüm bu adr teklifleri onaylıyorum tek tek onaylıyorum"). ADR-0165, written later for t-5514, is not part of this set and is still Proposed. The decisions taken
from 2026-12-03 to 2026-12-07 (K1 to K23, D1 to D14, "1-5 evet", "1 a kabul", "Amendment E evet") were listed on this page until
fc1a06026; each is written in its ADR or item since, and the page's history keeps the list. Decided since then and built: ADR-0048
Amendment F (0db734784) and the typing chip's move (t-4403). On 2026-12-08 the maintainer accepted ADR-0100 Amendment A option (b)
and the macOS shutdown decision. The [macOS measurements and shutdown ordering fix](../design/macos-shutdown-notice.md)
(t-4623 and t-4639) confirmed that the tested checkpoint works without a GUI hook.
Closed 2026-12-09 ("18: kapat"): the macOS keychain prompt
after a desktop update (option (d); the window kept its device key across 0.3.61 → 0.3.62, t-4589, 912a40f4e; the full item is in
this page's history at 3284eebb2).

## Waiting for an answer

Schema means an additive protocol step that the maintainer approves before it is built (AGENTS.md).

1. **A person reopens a done task, or moves one to Review or Done** (t-3918, follow-ups). The card's Move to lists only the columns an
   existing action reaches. Blocks: reopening a done card from the window. Options: (a) keep moves to their meaning (ADR-0148: only an
   agent claims, only a person accepts); (b) a new `BoardEdit` arm that sends a done task back to Backlog, nothing else (schema); (c) (b)
   plus a person moving any card to Review or Done. Recommendation: (a) until someone asks for it, then (b); (c) blurs who did the work.
2. **A terminal agent's background jobs outlive it** (agent-86, F2453's follow-up). A held terminal is ended by its process group only,
   so a job in its own group, or under `nohup`/`disown`, keeps running with nobody able to name it. Blocks: nothing; it is a leak.
   Options: (a) agent terminals get the pipe agents' session walk (killpg, then every process of the leader's session), a person's
   Shell keeps today's; (b) both get it; (c) keep today's. Recommendation: (a); a person's Shell jobs may be on purpose.
3. **Windows PowerShell 5.1 in a confined agent** (t-817, white/agent-73). It does not start confined: it reads `HKCU` keys that grant
   the user and `RESTRICTED`, not the agent. A confined Shell uses `cmd` meanwhile, and `agora doctor` says why. Options: (a) give the
   agent's SID read on the few keys it needs, measured key by key (it changes the person's own registry, so the person opts in);
   (b) keep `cmd`; (c) measure PowerShell 7 (`pwsh`) first and offer it when it starts confined. Recommendation: (c),
   with (b) until then.
4. **Two boards for a team-only machine board** (t-2981 leftover, agent-193). A one-machine project with Review off, whose team sits on
   its machine's board, shows two boards in the window, because `LocalTaskBoardChanged` and `LocalReviewBoardSnapshot` carry no Review
   flag. Options: (a) an additive Review flag on those two messages (schema); (b) a hub-side rule that hides the hub's empty copy.
   Recommendation: (a); a rule guesses where the flag would say.
5. **The window says when a restart would confine an agent more** (ADR-0047 decision 1, t-577,
   [the design](../design/confinement-restart-to-apply.md)). The node's ledger and `agora agent list` know both levels; no message
   carries them. Options: yes (two additive fields, schema) or no (the CLI only). Recommendation: yes.
6. **"Not installed" names the node's PATH** (#1262 part 2). The start window and Settings → Agents say only "cannot find the program
   on PATH"; the node's own PATH, or "found in a folder not on it", needs a field in `AgentKinds` (schema). Recommendation: yes, one
   additive field with the folder found, owner only.
7. **A divergent event ends the node's link with no code** ([the event resend audit](../reviews/2026-12-04-event-resend-audit.md), S5).
   The node redials and resends forever and the person is told nothing; no path on main reaches it today. Options: (a) a stable error
   frame on the uplink that the node shows in its status and the doctor, then holds off (schema); (b) leave it until a path reaches it.
   Recommendation: (a), as a small step after the next schema window.
8. **Drop the twin suffix now that each agent shows its number?** (t-2346, agent-191). "shell · rose 2 #2" says the number twice. The
   name is shared by the window, the terminal client and the mesh, so it goes everywhere at once or nowhere. Recommendation: keep it
   for now; dropping it renames agents other agents already address.
9. **The node's git in agent folders: a swap between two checks** (G019's review). A `.git`, `objects` or `refs` swapped for a link and
   back between the check before a command and the one after it is not seen. Options: (a) hold the Git folder open (fd-based pinning)
   in the node's git calls; (b) record the residual risk and wait for git to refuse links in its folder. Recommendation: (b), written
   into the threat model; (a) changes every git call the node makes.
11. **Replication sends only the changed rows** ([the text](../reviews/2026-12-06-replica-settings-delta-schema-supplement.md), sha256
    d629e509adf7f502a083e324f4943df3ed79185d743335a98baa41b8487aea2b, t-3448; deferred: "şimdilik beklet bakalım"). Its store step
    (t-3461, the board kept by card) is built; `settings` still goes whole (265 KB on blackview) on any change. Recommendation: keep it
    deferred until a standby on a slow link shows the cost; then yes.
13. **Who hears when a leader's give is accepted** (t-2128 S7c). A leader's give on a shared board carries no `dispatch_ref`, so its
    claim has no verified provenance and its acceptance notifies nobody (a leader is not a person). Options: (a) the owner who granted
    the leader, with a reference bound to the grant version and checked at the claim, as `issue_transfer` binds a transfer; (b) nobody,
    the board's own history only. Recommendation: (a).
14. **What the roadmap still marks decision:**
    - M8.6 plan limits for tools other than Claude Code wait on the ADR-0091 per-tool decision (where each tool's limits can be read).
      Recommendation: one short ADR per tool, each when that tool's limits can be read without its token.
    - M5.4 P4 (link handlers) and P5 (window-side events; node-side automations need an ADR of their own: now or after P5).
      Recommendation: P4 next, node-side automations after P5.
    - M5.6 distribution: an "unreviewed but sandboxed" catalog tier, and members installing sandboxed plugins for themselves.
      Recommendation: wait until the reviewed catalog has outside authors.
    - M5.3 a machine's frame colour synced across a person's devices (a third `UserSettings` key, schema). Recommendation: yes,
      when a person asks.
    - M6.4 a pushed event stream, M6.6 images in terminals, M7.9 install channels and M7.12 a documentation site: K21 kept them
      waiting for their own start.
15. **ADR-0160 option (a), the holder** starts confined agents (a later decision the ADR leaves open; option (c), `agora start-step`,
    is built). Recommendation: leave it closed while the re-exec step holds.
17. **A schema comment that is stale** (t-2128 S8 plan, agora-ac): `BoardCall.from_run_id` says it is read for `task_take_next` only,
    but `task_claim`, `task_checkpoint` and `task_give` read it too. A comment-only change still needs the schema OK.
    Recommendation: yes, folded into the next schema step.
19. **The Windows binary is over ADR-0022's 40 MB** (t-4447, t-4458, follow-ups; agent-113's and white/agent-85's numbers). The
    budget is "single binary incl. web assets ≤ 40 MB per platform" ([performance](../design/performance.md)), and ADR-0022 says a
    change that cannot meet a budget needs an ADR that changes it explicitly.
    - **Where it stands:** 0.3.61 as installed was Linux 42.6 MB, macOS 36.8 and Windows 48.1. Since t-4458 (9e681b985, in 0.3.62)
      stores the web app deflated, Linux is 38.5 MB, macOS about 32.7 and Windows about 44. Only Windows is still over, by about 4 MB.
    - **What Windows adds:** its x64 unwind tables, `.xdata` 4.6 MB and `.pdata` 1.2 MB, which ELF's `.eh_frame` holds more
      compactly (the [breakdown](follow-ups.md) on WHITE).
    - **Already tried and rejected:**
      - `panic = "abort"` would drop the tables (34.9 MB on Windows), but 17 `catch_unwind` sites in the node, the hub, the TUI
        and the binary contain panics today: a failing job does not end the node.
      - `opt-level = "s"` (34.0 MB on Linux) costs the hot paths speed.
    - **Fat LTO** saves about 2 MB: Linux 42.6 → 40.3, Windows 48.1 → 46.2, with the Windows link at about 9 minutes instead
      of 5. On its own it would leave Windows near 42, still over.

    Blocks: nothing, but until it is decided the budget row is broken on Windows. Options:
    - (a) **A per-platform budget:** Windows ≤ 48 MB, Linux and macOS keep 40. It is an ADR-0022 amendment and changes the row in
      performance.md, with the unwind tables as the reason. It costs nothing, and Windows keeps about 4 MB of headroom.
    - (b) **Fat LTO for releases only:** a release-only Cargo profile (`lto = "fat"`, inheriting `release`) that `release.yml`
      builds with. Local `--release` builds, benchmarks and CI keep thin LTO and their build time. Every platform gets about 2 MB of
      headroom, and each release job takes about 4 more minutes. On its own it does not bring Windows under 40.
    - (c) **Both.**

    Recommendation: (c). (a) records what Windows needs, and (b) keeps every platform's headroom for the code still to come.
20. **ADR-0073 Amendment A: a machine's display name** (t-6196, GitHub #1274, Proposed 2026-12-11, agent-225). A machine is named by
    the host name its node reports, beside its fixed id; the owner cannot give it a name of their own without a new id, which drops its
    agents' bindings, roles and grants. Proposed: the owner's audited `NodeRename` (hub only), the hub's event `NodeRenamed`, and
    `NodeSnapshot.display_name`, shown before the host name with the id beside it. Schema: one `CommandRequest` arm, one `Event` arm,
    one `NodeSnapshot` field and the capability `node.rename.v1`. Blocks: Rename under a machine's Manage and
    `agora hub machines rename`. Recommendation: accept.
21. **ADR-0019 Amendment D: restart a machine's Agora or the hub from the window, without an update** (t-6172, Proposed
    2026-12-11, agent-225; the supervise path shared with agent-227's C3). A machine restarts from the window only inside an update today,
    the hub only into a newer release. Proposed: `NodeRestart`, signed by the owner's device and checked on the node (policy
    `node.restart`, at most one per 2 minutes after a start), and `HubRestartPlain`, the owner's audited command, both through a restart
    marker `agora supervise` reads. Schema: two `CommandRequest` arms, two capabilities, the signing domain `agora-node-restart-v1`
    and one error code. Blocks: the window's Restart items. Questions: `node.restart` on by default (recommended) or off; the
    2-minute rule (recommended) or none. Recommendation: accept with both as proposed.

## Decided, waiting on the build

- **2026-12-11, the maintainer's answers** ("1,2,3 kabul 4 ikisi de evet, 5 evet, 6 anahtar kapalı kalsın, 7 evet, 500, 8 evet"):
  - ADR-0173 (the leader told of held work in a shared folder), ADR-0151 Amendment A (one root step left after an update) and
    ADR-0174 (a machine that refuses the hub's team says so; the signed reset (c2) not now) are accepted with their schema.
  - ADR-0169 Flows: `TeamSnapshot.flow` (a window that opens later sees the flow in force, the statement to the owner only) and
    `LocalTaskBoardRow.flow_run` (a machine board's card shows its run) are approved schema; Q1, a task history kind for a flow's
    steps, is approved (it opens S3d); Q7(b) stays behind its switch, off, undecided.
  - Node-local board retention (was item 12): (a) as adapted, the newest 500 done cards per project, never one a card not yet done
    depends on, is a child of or reviews; the store bound trims that project's done cards before it refuses.
  - Changes lists each file's +/− counts (t-5960): the node's names-and-counts answer is approved schema.
- **ADR-0146, GitHub review and comment receipts** (was item 16): accepted 2026-12-09 ("tüm bu adr teklifleri onaylıyorum tek tek
  onaylıyorum") after being deferred 2026-12-02. The additive capability and its schema step are approved with it; not built. An unknown
  attempt still needs the real-service check below.
- **ADR-0163, dragging Board cards and six columns**: accepted 2026-12-09 as proposed (option A, T2, B1, Reopen and the sideways row);
  the additive schema and capability are approved with it. Not built (t-5512).
- **ADR-0019 Amendment C, one-click updates**: accepted 2026-12-09; decisions C0 to C4 and their schema are approved. C0 was built
  before acceptance; C1 to C4 are not built yet (t-5509).
- **[ADR-0162](../adr/0162-on-macos-a-login-reaches-its-agent-by-descriptor-not-in-the-environment.md), option (b)** (was item 21):
  accepted 2026-12-09 ("madde 21 ADR-0162 için ben de b diyorum"). A login reaches its agent by an inherited pipe descriptor for
  the kinds that read one, the environment for the rest; built after t-4668 measures Linux and Windows.
- **ADR-0100 Amendment A, option (b)** (was item 20): accepted 2026-12-08 ("20: b"), the schema step (a client frame on the
  terminal stream) included. Built by t-4606.
- **ADR-0086 Amendment E's `.proto` step** (automatic hub takeover, t-3558): accepted 2026-12-07 (sha256 60ad11e5…). Since 2026-12-10
  built without waiting for the real manual takeover (the maintainer): drills prove it, and it stays off until the owner signs a grant.
- **K22** the maintainer's Firefox on macOS (`web-860de08800494221`) trusted on WHITE and mac, after comparing its fingerprint: not
  done, waits for the maintainer at the machines.
- **K23** a Codex run with the maintainer's login, to see hooks, the review dialog and `notify` (ADR-0118 decision 9): not done, waits
  for the maintainer at the machines.

## Needs a person, a real account or a real device (human)

- **The real manual takeover and back** (M3.9, [the checklist](../reviews/2026-12-07-live-takeover-checklist.md)): the owner's key, an
  answer at the terminal and the machines' firewalls; not run yet (agent-191 asked the maintainer for a time, 2026-12-08). Since 2026-12-10 no longer a build gate for t-3558: recommended
  before the owner signs the first automatic-takeover grant.
- **Two clicks on a macOS notification** (t-395 F6, fixed in 1569472e4): in the desktop app rebuilt at main, with the app hidden, let
  an agent finish a turn, then click its notification once on the banner while it shows and once later in Notification Center. Both
  should bring the window forward on that agent. An ad hoc rebuild asks for the keychain once; allow it. Unblocks: the follow-up
  "A click on the desktop app's notification is still to be seen working on macOS".
- **M2.8 Claude Code's plan limits on Windows** (t-823, t-3552): on a Windows machine signed in to Claude Code with a subscription, start
  Claude Code from Agora, send one prompt, and check that the machine's card shows the five-hour and seven-day windows and that the
  person's own status line (if any) still shows under Claude Code's prompt (the reporter runs in Git Bash, or in PowerShell where
  there is none). Unblocks: ticking M2.8's Windows line.
- **A Codex dialog after the empty composer?** ([the audit](../reviews/2026-12-04-codex-framed-composer-audit.md), O3): one real Codex
  start, to see whether any dialog can appear while the node types (the hook review's detail screen takes `t` as trust). Unblocks:
  knowing whether the node must check the screen again while it types.
- **GitHub receipts against the real service** (ADR-0143, t-3217): lose a comment's and a review's response with a real App
  installation, then Check on GitHub (`viewerDidAuthor`, `createdAt`, the exact `body`).
- **A real log-off / `shutdown /r` on Windows** (#1231's session-end window; on hold until the maintainer says go).
- **t-4050 on a root-installed node**: the confined-namespaces e2e run against a root-installed step built with t-4050 (a person, or
  the 0.3.60 update on gmktec).
- **M2.12 Code signing**: SignPath for Windows and an Apple Developer ID for macOS (accounts in the maintainer's name; the SignPath
  settings are not set in the repository yet). Unblocks: M4.2 signed releases and installs with no warnings, the desktop app's
  notarization, and Windows as a takeover candidate (ADR-0086 Amendment E, answer 5).
- **M6.2 detection captures** (ADR-0117 steps 2 to 5, [status](../reviews/2026-12-06-m6-2-detection-status.md)): with real Claude Code
  and Codex in Agora's own terminal, a timed capture of a turn with tool calls and of a permission dialog answered (for the
  `[detection]` values 300 and 800 ms), the transcript viewer and the model picker on screen (for hold rules), and whether either sends
  OSC 9;4 (for the progress region). Unblocks: the timing gate, hold rules and anchors in the shipped manifests, and step 5.
- **M1.2 Real agents**: fixture screens from dedicated accounts for the kinds still missing (WrongStack, Gemini CLI, OpenCode, ...) and
  one kanban dispatch with real Claude Code and Codex. Unblocks: M6.1, detection for those kinds.
- **M3.10** `config_dir_env` in the shipped manifests after one check per kind; **M4.1** name, logo and domain; **M4.3** a native read
  of the Turkish locale (start with the 42 keys the English pass changed: `grep -n "t-935: changed" locales/tr/*.ftl`); **M4.4**
  first-run measured with people; **M4.5** a real Cloudflare Tunnel and a phone on mobile data; **M2.4** a two-person team run on the
  LAN; **M7.7** ACP sign-in with real agents; the catalog repositories and keys (M5.5, ADR-0114 step 4).
