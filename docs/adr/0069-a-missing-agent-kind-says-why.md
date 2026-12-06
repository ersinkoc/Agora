# 0069. A missing agent kind says why, and a trust hint names the real binary
Status: Accepted (Amendment B: Accepted 2026-12-05)
Date: 2026-11-14
Accepted: 2026-11-14 (maintainer's explicit answer to a question listing each Proposed ADR with its summary and "approve as proposed": they ticked 0064, 0065, 0066, 0069, 0071, 0072 and 0074). The open questions' proposed answers stand.

Origin: the Windows agent's first-time-user findings (2026-11-14): "WrongStack: not installed" says nothing about what was looked for or where; a pasted `agora node trust …` fails on a machine where `agora` is not on PATH. The built-in manifests (PR #460) removed the main cause (a release node had no manifests); this closes the explanation gap with two additive fields.

## Context
`agent.kinds` tells a client each kind's name and whether it is `installed`. A greyed kind gives the person no way to fix it: it does not name the program the node looked for, and the start window's trust hint cannot name the binary the person has to run on the machine. Both facts are known to the node and are not secrets.

## Decision
1. `AgentKind` gains an optional `program` field: the program name the node looks for (the manifest's `process.names[0]` or launch program, a bare name such as `wstack`, never a path). Clients show "This machine cannot find `wstack` in its PATH. Install it there, or start the node from a terminal where it runs." (the sentence already exists in `locales`). The node's PATH is never sent (it can hold private folder names).
2. The node's report gains an optional `binary` field: the file name and containing folder of its own executable **only when that folder is not on the node's PATH** (so the client can say "run it from that folder"); otherwise empty. A full path may contain a user name: clients show only the last two path components unless the person opens "Show the full path".
3. Both fields are optional and additive, covered by golden fixtures and a capability (`kinds.program`); an old node sends nothing and clients fall back to today's sentences.

## Consequences
Two proto fields and fixtures, `protocol.md`, the node filling them from data it already has, the web and TUI sentences. No behaviour change for starting agents.

## Amendment (2026-11-15, #598; accepted by the maintainer the same day in chat: "accepted all")
- `NodeSnapshot.binary = 11`: the snapshot's copy of `NodeOnline.binary` from the node's latest start, so a window that connects later learns it too. Additive, like the two fields above.
- Only the hub's owner receives the full path. The hub sends everyone else (members, viewers) the file name alone (`agora`, `agora.exe`), in the snapshot and in live and replayed `NodeOnline` events: any folder may hold the machine's user name, the one the program is in too when it is kept straight in the user's home (`/home/alice/agora`), and the hub cannot tell which folder is a home on another machine (#598 cross-review). This replaces, for them, the "last two path components" of decision 2; the owner's client still shows the last two unless asked for the whole path.

## Amendment B (Accepted 2026-12-05, proposed 2026-12-04, #1262 part 2): a kind found in a common folder the node does not look in says where
Status: Accepted (the maintainer, 2026-12-05, to agent-191: "adr lere önerdiğin her şeye katılıyorum", option (a)).

### Context
#1262: a person installs an agent with its own installer (or `npm i -g`, `cargo install`, `pipx`), which puts the program in a
folder such as `~/.local/bin` or `~/.cargo/bin`. Their shell has that folder on its PATH; the node does not, because the node's
PATH is the one `agora service install` wrote into the service from the shell it ran in (or the session's, on Windows). The window
then says only "This machine cannot find `x` in its PATH", which does not tell the person that the program is there and only one
folder is missing. `install_dirs` (manifest field 13) covers kinds whose installer folder is known; it cannot cover every way of
installing. The node's PATH itself stays private (decision 1).

### Decision
1. `AgentKind` gains `found_outside = 11` (string), set only when `installed` is false: the first folder of a **fixed list** of
   common program folders that holds a runnable file named `program` and is not on the node's PATH, written home-relative
   (`~/.local/bin`). Empty otherwise, and from an old node. Capability `kinds.found_outside`.
2. The list is fixed per operating system in `agora-platform`: on Linux and macOS `~/.local/bin`, `~/bin`, `~/.cargo/bin`,
   `~/.npm-global/bin`, `~/.bun/bin`, `~/.deno/bin`, `~/go/bin`, `~/.volta/bin`, `/usr/local/bin`, and `/opt/homebrew/bin` on
   macOS, `/snap/bin` on Linux. Windows starts empty until the Windows machine names its folders. nvm's versioned folders
   (`~/.nvm/versions/node/<version>/bin`) are not probed: the version changes and the folder would have to be guessed.
3. Nothing is run or read: a file's existence and its right to run, as `locate` already checks. Because the value is always one of
   the fixed strings, it names no user and no folder the person chose, so the hub sends it to every role unchanged (unlike
   `NodeOnline.binary`). The node's PATH is never sent.
4. The start window and Settings → Agents say, when the field is set: "This machine has `x` in `~/.local/bin`, but Agora there does
   not look in that folder. On that machine, run `agora service install` again from a terminal where `x` runs, then restart
   Agora." (Windows: sign out and back in, or restart Agora there, once its folders are named.) Without it, today's sentence. The
   CLI (`agora agent kinds`, `agora doctor`) says the same from the node's answer.

The fixed Windows folders named for t-2572 are `~/.local/bin`, `~/.cargo/bin`, `~/.bun/bin`, `~/AppData/Roaming/npm`,
`~/.deno/bin`, `~/go/bin`, `~/AppData/Local/Microsoft/WinGet/Links` and `~/.wrongstack/bin`, in that order. The probe checks
native executable names and Windows command shims by file metadata. It does not open or run them.

### Consequences
One proto field with a golden fixture, `protocol.md`, the probe in `agora-platform` (one list per OS), the node filling it in the
kinds answer, the web and CLI sentences in en and tr. No change to how agents start: a program found outside the PATH is still not
started from there.

### Implementation (t-2572)
Built in steps: the probe (`agora_platform::common_program_folders`, `agora_node::doctor::find_program_outside_path`, 1dd13952a),
`agora doctor`'s `agent-outside-path` (0ef3fdbca), the window's sentence (836b3a86f, d26797160), then the wire step:
`AgentKind.found_outside = 11` with the capability `kinds.found_outside` (offered by the node, agreed by the hub), the node filling it
in its kinds answer for a kind that cannot start, golden fixtures in `schema/fixtures/kinds-found-outside/`, and `agora agent kinds`
printing it as a fourth column (a data line, not a sentence; `agora doctor` keeps the sentence).
