# Decisions that wait on the maintainer

Date: 2026-12-08, after 0.3.61 (t-4449). One page of everything that waits on the maintainer today, gathered from the ADRs and their
amendments, [follow-ups](follow-ups.md) and the [roadmap](roadmap.md). Each line says what it is, what it blocks, the options and our
recommendation (agent-197 and agent-191 unless it says otherwise). A decision is recorded where the item lives (the ADR's status, the
follow-up or roadmap line) and its line here is removed in the same commit.

No ADR is Proposed today, and one amendment is: ADR-0100 Amendment A (item 20). Every other ADR is Accepted (its status line
says when and with which words), except [ADR-0146](../adr/0146-github-review-and-comment-receipts.md), which the maintainer deferred
("Ertele", 2026-12-02). The decisions taken
from 2026-12-03 to 2026-12-07 (K1 to K23, D1 to D14, "1-5 evet", "1 a kabul", "Amendment E evet") were listed on this page until
fc1a06026; each is written in its ADR or item since, and the page's history keeps the list. Decided since then and built: ADR-0048
Amendment F (0db734784) and the typing chip's move (t-4403).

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
10. **A macOS power-off notice** (follow-ups "OS shutdown notices"). Linux writes the node's state before shutdown since K19 (logind
    delay lock). The [macOS design note](../design/macos-shutdown-notice.md) recommends measuring the existing signal path first and
    considering a best-effort login-session checkpoint only if the measurements show a gap. The maintainer's implementation decision is open.
11. **Replication sends only the changed rows** ([the text](../reviews/2026-12-06-replica-settings-delta-schema-supplement.md), sha256
    d629e509adf7f502a083e324f4943df3ed79185d743335a98baa41b8487aea2b, t-3448; deferred: "şimdilik beklet bakalım"). Its store step
    (t-3461, the board kept by card) is built; `settings` still goes whole (265 KB on blackview) on any change. Recommendation: keep it
    deferred until a standby on a slow link shows the cost; then yes.
12. **Node-local board retention** (G020 (b) recheck, gmktec/agent-2). The shared board has per-project active and archive limits
    (ADR-0148); a node-local board keeps every task. Options: (a) the shared board's limits on node-local boards too; (b) keep all.
    Recommendation: (a), with the same defaults, so a long-lived machine board stays inside the terminal client's snapshot limit.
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
16. **[ADR-0146](../adr/0146-github-review-and-comment-receipts.md), GitHub review and comment receipts** (deferred 2026-12-02). An
    unknown attempt stays unknown until it is checked by hand. Recommendation: keep deferred until GitHub actions are used in practice.
17. **A schema comment that is stale** (t-2128 S8 plan, agora-ac): `BoardCall.from_run_id` says it is read for `task_take_next` only,
    but `task_claim`, `task_checkpoint` and `task_give` read it too. A comment-only change still needs the schema OK.
    Recommendation: yes, folded into the next schema step.
18. **The macOS keychain asks again after every desktop app update** (agent-191, mac/agent-67, 2026-12-08). The item is not the saved
    hub: the shell keeps the hub's address and pinned CA in `hub.json`, a file in its config folder. The item is WebKit's
    "Agora WebCrypto Master Key", which protects the window's stored keys (the device key it signs approvals with, ADR-0028). macOS
    lets only the build that stored it read it, and an ad hoc signature (`signingIdentity: "-"`, desktop.yml, release.yml) is new in
    every build. So each update asks for the login password, and a start behind a locked screen waits on the prompt
    ([the app's notes](../../apps/desktop/README.md)). Also open: after "Always Allow" the app still logged
    `Cannot store WebCrypto master key, error -60008` (follow-ups, t-634), so even one build may ask again. ADR-0048 decision 4 keeps
    keys out of the operating system's keychain, and OS code signing is the maintainer's separate decision (ADR-0048, ADR-0099).
    **Seen on the Mac, 2026-12-08:** the update from the 0.3.61 to the 0.3.62 dmg (both ad hoc) started without any prompt. It opened
    the saved hub and connected, and its log had no keychain lines. So "every update asks" does not hold on today's macOS. Two
    readings are possible:
    - the item now reads without a prompt;
    - WebKit could not read it and quietly made a new master key, which would leave the window's stored device key unusable.
    **The device key survived this update (t-4589).** The installed 0.3.62 bundle is timestamped 2026-12-08 18:00:35 UTC, and the
    successful upgrade had been recorded by 19:31 UTC (`2c7ae2626`). The desktop hub has one `Desktop app · macOS` registration,
    `web-035c1969e6aec1a1`, first registered on December 2 at 19:07 UTC and signed again on December 8 at 19:40 UTC. Its public-key
    SHA-256 prefix `276f22b630550f76` matches the Mac node's trust record for that ID, which dates to December 5 at 21:04:51 UTC.
    The hub writes `signed_at_ms` only after verifying the fresh signature and matching the public key already bound to the ID.
    The available macOS logs after the update have no `WebCrypto master key` or `-60008` match. The verified registration establishes
    that the window could still sign with the old device key. [Hub registration check](../../crates/agora-hub/src/devices.rs)
    Options:
    - (a) **A stable self-signed identity, kept as CI secrets.** No fee. Gatekeeper still asks for `xattr -d com.apple.quarantine`,
      and whoever holds the certificate's key can build an app that reads the item. Not measured: a self-signed certificate has no
      Apple Team ID, and macOS may then tie the item to each build's own hash as it does for ad hoc ones. In that case (a) changes
      nothing. Measuring it uses a person's login keychain, so it needs someone at the Mac: two builds signed with one identity, the
      second started after "Always Allow" on the first.
    - (b) **An Apple Developer ID.** Needs an Apple Developer Program membership in the maintainer's name, about 99 USD a year
      (an organisation also needs a D-U-N-S number). The release job signs with the hardened runtime and notarises (`notarytool`,
      an App Store Connect API key as CI secrets; Tauri takes them as environment variables), which adds minutes to the job. It is
      the only option that removes both the prompt on update (the item is tied to the team, not to the build) and the
      quarantine step. It is also what Secure Enclave keys would need later (ADR-0099 decision 4).
    - (c) **The device key leaves WebKit's storage**: the shell holds it in an owner-only file, as the terminal client does, and
      signs for the page. That is a native bridge for the hub's page (against ADR-0048 decisions 2 and 4), so it needs an ADR. The
      shell would have to show the fields it signs and sign only messages it built from them (as ADR-0099 decision 4 wrote), and the
      key would lose the keychain's protection from the person's other programs. Weeks of work for a prompt.
    - (d) **Live with the prompt.** No cost. Each update asks once per Mac. It teaches people to type their login password into a
      prompt after every update, and a start behind a locked screen stays stuck.

    Recommendation: (b) when the maintainer takes on the yearly fee. Until then, (d), with the prompt explained in the install guide.
    Try (a) only if the measurement above shows the item survives a rebuild. Not (c).
    Option (d) is enough for the observed upgrade, and the maintainer can close this item.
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

20. **A terminal client that watches again after a resize loses history rows** ([ADR-0100 Amendment A](../adr/0100-the-terminal-repaint-carries-the-programs-modes-and-its-history.md#amendment-a-proposed-2026-12-08-a-client-that-watches-again-takes-what-its-old-stream-held-before-the-new-screen),
    t-4606, agent-205; follow-ups "Terminal history can lose a row on resize re-subscription"). When `agora tui` watches again after a
    size, it drops what its old stream still held. A clear or a smaller size there moved rows into the node's history that never reach
    the pane's. Two ignored tests on main are red 20/20 (059661db8, f47121931). Blocks: those tests and the follow-up; the web window
    is not affected. Options: (a) accept the gap; (b) an in-band repaint: the client asks on its open stream, and the node queues the
    screen behind what the stream holds (a new client frame on the terminal stream, the hub copies it; no hot-path change);
    (c) a stream position counted on the PTY read path, with two subscriptions at once. Recommendation: (b). Soft wraps at the
    history/screen boundary, and between emulators, stay a named limit in every option.

## Decided, waiting on the build

- **ADR-0086 Amendment E's `.proto` step** (automatic hub takeover, t-3558): accepted 2026-12-07 (sha256 60ad11e5…). Built only after
  one real manual takeover and back on the real machines (below).
- **K22** the maintainer's Firefox on macOS (`web-860de08800494221`) trusted on WHITE and mac, after comparing its fingerprint: not
  done, waits for the maintainer at the machines.
- **K23** a Codex run with the maintainer's login, to see hooks, the review dialog and `notify` (ADR-0118 decision 9): not done, waits
  for the maintainer at the machines.

## Needs a person, a real account or a real device (human)

- **The real manual takeover and back** (M3.9, [the checklist](../reviews/2026-12-07-live-takeover-checklist.md)): the owner's key, an
  answer at the terminal and the machines' firewalls; not run yet (agent-191 asked the maintainer for a time, 2026-12-08). Unblocks: ADR-0086 Amendment E's `.proto` step and automatic takeover.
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
