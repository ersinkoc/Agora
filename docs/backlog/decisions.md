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

23. **ADR-0048 Amendment H: the hub's page may ask the desktop app for its own version and release page** (t-5509, Proposed
    2026-12-11, agent-227). ADR-0019 Amendment C's C4 (accepted) has the desktop app say that a newer desktop app is out, with a link to
    that release, but the page that would say it is the hub's page, and it cannot read the app's version. Every new command for that
    remote page has been its own amendment (A notify, B open in the browser, C zoom). Proposed: a fourth command, `app_release`. It
    takes nothing, answers the app's version and the release-list page (a constant in the shell), and opens nothing. Settings › About
    gains a "Desktop app" row, which adds "{version} is out" with a link when a newer release is known (owner of the whole hub). No
    schema. Blocks: C4. Alternative: a read-only global from an initialization script, which reaches every frame outside the grant.
    Recommendation: accept the command.

24. **ADR-0169 Amendment A: the hub runs a shared project's flow** (t-6269, Proposed 2026-12-11, agent-75). Flows run only on a
    machine's own board today; for a shared project the hub is the board's writer, so it runs the flow, and each machine checks the
    hub's steps against the owner's signed statement it keeps. Proposed: the hub relays the owner's own `FlowEnable`/`FlowStop` to the
    project's machines, which keep the statement only after checking its signature, team version and expiry (no new message);
    `TaskDispatch.flow_give = 10` (`FlowGive`), so a machine checks a flow's give against that statement and its own policy; a
    capability `flow.shared.v1`, so no older node reads a flow's give as a plain dispatch; a shared check runs only for the holder the
    machine itself recorded from the flow's give, never the hub's word; and Q1's history kind `FLOW_STEP = 20` (approved). Schema.
    Blocks: t-6269 (S3d). Alternative: a `TeamChanged.flow` field instead of the relay. Recommendation (agent-75 and agent-224):
    accept as proposed.

## Decided, waiting on the build

- **2026-12-11, the maintainer's answers, fourth round** ("ikisi de evet"):
  - ADR-0157 Amendment B (the owner forgets a known folder of a machine, t-6195 part 3, #1269; was item 22) is accepted with its
    schema, option (a): `KnownFolderForget` and `KnownFolderForgotten`.
  - t-6183 (a machine whose certificate lapsed shows "Needs to join again", M7.3): `NodeSnapshot.cert_ends_at_ms = 31`, filled by
    the hub from its own certificate rows, is approved schema.
- **2026-12-11, the maintainer's answers, third round** ("hepsi öneri gibi olsun": every waiting item as recommended; the full items
  are in this page's history at 4b756b351). The 0.3.68 cut waits for the in-flight work that is green soon (Flows offered, the gh
  read, the hub's held-work notice, input before output); the window's "Update everything" (t-5509 C3c) goes to 0.3.69.
  - Kept as they are, nothing to build: 1 (a person's Move to keeps ADR-0148's meanings; a done card's reopen when someone asks),
    8 (the twin suffix stays), 11 (replication of changed rows stays deferred), 14 (the roadmap's decision marks each start in their
    own time: one short ADR per tool for M8.6, P4 next and node-side automations after P5, no unsandboxed catalog tier yet, M5.3 when
    a person asks), 15 (ADR-0160 option (a) stays closed).
  - To build:
    - 2 (a): an agent's terminal is ended with the pipe agents' session walk; a person's Shell keeps today's.
    - 3 (c): [measured 2026-12-11](../reviews/2026-12-11-pwsh7-confined.md). PowerShell 7.7.0 also fails to start in a confined
      agent on WHITE. The confined Shell keeps `cmd`.
    - 4 (a): an additive Review flag on `LocalTaskBoardChanged` and `LocalReviewBoardSnapshot` (approved schema; built in t-6238
      step A, 35a5fbb00).
    - 5: already built before this round (t-577, 271e9d605): `AgentStarted.confinement` / `confinement_on_restart` and the window's
      "restart to apply"; nothing more to build (t-6238).
    - 6: already built before this round (t-2572, cc70bcb22, ADR-0069 Amendment B): `AgentKinds.found_outside` and the start window's
      line; nothing more to build (t-6238).
    - 7 (a): a stable error frame on the uplink for a divergent event, shown in the node's status and doctor, then holding off
      (approved schema; built in t-6238 step B: `EventRefused`, `link.event_refused`, the doctor's `hub-event-refused`).
    - 9 (b): the swap between the node's two git checks is written into the threat model as a residual risk.
    - 13 (a): a leader's accepted give notifies the owner who granted the leader, by a reference bound to the grant version and
      checked at the claim (approved schema). Built (t-6239): no new message for the reference, and `PersonalNotice.by_leader` (7)
      so the notice says the leader gave it.
    - 17: `BoardCall.from_run_id`'s comment names every reader, folded into the next schema step (approved).
    - 19 (c): an ADR-0022 amendment sets Windows' budget to 48 MB (Linux and macOS keep 40), and releases build with a fat-LTO
      profile.
- **2026-12-11, the maintainer's answers, second round** ("evet 0.3.68 çıkar, D ve A ikisi de kabul"; were items 20 and 21):
  - ADR-0019 Amendment D (restart a machine's Agora or the hub from the window, without an update, t-6172) is accepted with its
    schema: `node.restart` on by default, and the 2-minute rule after a start.
  - ADR-0073 Amendment A (a machine's display name, t-6196, GitHub #1274) is accepted with its schema.
  - A 0.3.68 patch release, once the fix for a list made while an agent starts losing its launch level and account is on `main`.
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
