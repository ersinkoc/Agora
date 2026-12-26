# 0154. Pick an agent's earlier session when starting it
Status: Accepted
Date: 2026-12-04

Accepted: 2026-12-04 (the maintainer's explicit message "0154 kabul"). The open questions' proposed answers stand: decision 4
option (a), an 80-character title, owner-only and never stored by the hub; a `recent` session needs no second click; 50 rows.

Origin: the maintainer (2026-12-04): when an agent is added, the start window should bring that kind's session history for the
folder, offer a new session or one of the earlier ones (warning about those already open in Agora), and start the chosen one with
the kind's resume.

## Context

ADR-0060 resumes only what the node's own ledger knows: an agent Agora started, interrupted by a restart, resumed under the same agent
id. A conversation the person had with Claude Code or Codex in a plain terminal, or an Agora agent that was closed and forgotten
(ADR-0053), cannot be brought back from the window: the person has to open a terminal on the machine and type
`claude --resume <id>` or `codex resume <id>` there, and Agora then sees only a shell.

The agent tools keep these conversations on the machine, in files the node already reads for other purposes:

- **Claude Code**: `~/.claude/projects/<folder>/<session>.jsonl`, one record per line, each with `cwd`, `sessionId` and `timestamp`
  (ADR-0042 usage, ADR-0150 last reply). The project folder's name is a lossy encoding of the path, so the `cwd` field decides the match.
  An account launch (ADR-0134) keeps its sessions under that account's `CLAUDE_CONFIG_DIR`, not under `~/.claude`.
- **Codex**: `~/.codex/sessions/YYYY/MM/DD/rollout-<time>-<id>.jsonl`, first line `session_meta` with `payload.id` and `payload.cwd`
  (the manifest's `[session.file]`). Seen on this machine (codex-cli 0.17x): a file can hold a second `session_meta` with an older id,
  so the first line names the file's session; whether `codex resume` appends or writes a new file is checked before building (step 1).
- **ACP kinds**: ACP has `session/list` in newer agents and `session/load`; a kind whose adapter offers neither shows no history.
- **WrongStack**: `wstack --resume <id>` exists; where it keeps sessions is checked before its manifest gets a `[sessions]` section.

Launches carry their settings through `AgentLaunch`, signed over `directory-action-v1` … `-v5` (ADR-0052, 0059, 0066, 0134). Listing a
kind's accounts is already a signed, owner-only query answered in the command result (`AgentAccounts`, ADR-0134 decision 4); the same
shape fits a session list.

## Decision

1. **Which sessions exist is data in the manifest.** A new `[sessions]` section (engine bump) says where a kind's sessions live and
   how to read one file's head:

   ```toml
   [sessions]
   glob = "{config_dir}/projects/*/*.jsonl"   # {config_dir}: the account's folder, else the kind's [status_line] config_dir
   id = "sessionId"                           # or id_from = "file_stem"
   cwd = "cwd"
   time = "timestamp"
   # optional, see decision 4
   title = { select = { path = "type", equals = "user" }, text = "message.content" }
   ```

   Codex reuses its `[session.file]` keys. No kind-specific Rust; a kind without `[sessions]` (or without `[resume] argv`) shows only
   "New session". `AgentKind.sessions` (field 12; 11 is held by ADR-0069 Amendment B) tells a window the kind can list.

2. **The list is a signed owner query, answered only in the command result.** `AgentSessions { kind, path, account_id, authorization }`
   (`CommandRequest` 188) answers `AgentSessionsResult { sessions }` (`CommandOk` 85), capability `agent.sessions.v1`. The authorization
   is `directory-action-v1` with operation `sessions`, the folder in the path field and the kind; the node applies the same folder
   checks as a launch there (ADR-0052) and the K17 owner-device rule of `AgentAccounts`. Never in an event, a snapshot, the event store
   or an audit row. Bounds: files whose `cwd` equals the folder exactly (after the node's own canonicalisation), newest first by file
   time, at most 50 rows, at most 64 KiB read per file head and 2 s per request; an unreadable or odd file is skipped.

   Each `NativeSession`: `session_id` (only ids `argv_safe` accepts, ADR-0060), `started_at_ms`, `updated_at_ms`, `size_bytes`,
   optional `title` (decision 4), and `open_agent_id` + `open_state` (decision 5).

3. **Starting a picked session.** `AgentLaunch.resume_session_id` (field 11). When set, the authorization is `directory-action-v6`: the
   v5 fields, then the session id, before the nonce, with a new signing fixture; a launch without it keeps v1/v3/v4/v5 exactly, so a hub
   can neither add, swap nor drop a session. The node:
   - accepts only an id its own list (decision 2) returns for that kind, folder and account at launch time, else
     `agent.session_not_found {kind}`, and **never falls back** to a new session or to `[resume] fresh_argv`;
   - refuses an id held by a running or `still_running` agent (decision 5) with `agent.session_in_use {agent_id}`;
   - runs the manifest's `[resume] argv`, then the per-run flags a new launch adds (hooks, MCP config, skills, status line), then the
     chosen launch options and settings, each only where the kind's manifest marks it valid on a resume (`[resume] settings = true`,
     checked per CLI version); never `[session] id_args` (`--session-id` and `--resume` together are refused by Claude Code);
   - creates a new agent id in the ledger with the picked id as its native session, so ADR-0060 Resume works for it afterwards;
   - with an account (ADR-0134), lists and resumes only within that account's folder: no session crosses accounts.

   The routed `AgentStart`, the mesh `agent_start` (helpers) and the node's control socket's unsigned path get no such field.

4. **What text leaves the node: the title.** A first prompt is conversation content, which ADR-0060 keeps out of the ledger. Options:
   - **(a) recommended:** an optional title, the first person message (`origin` human per ADR-0150's `[reply]` rules), control characters
     removed, cut to 80 characters, sent only in this owner-only command result and never stored by the hub; the window shows it as text,
     never as markup. Without it a list of ids and times is hard to choose from.
   - (b) no text: id, times and size only.
   - (c) the title only on the machine's own window (control socket), (b) through the hub.

5. **Sessions open in Agora are marked and protected.** The node matches each row against its ledger: a running agent with that native
   session gives `open_state = running` and its `agent_id` (the window shows "Open in Agora" and **Go to it** instead of Start); an
   interrupted agent gives `interrupted` (the window offers that agent's existing Resume, so no second agent is made for one
   conversation); a `still_running` one (ADR-0060 implementation note) gives `still_running` and is refused like `running`. A session
   written to in the last 2 minutes by no Agora agent gives `recent`: the window warns "may be open in another terminal" and still
   allows it, because a session open outside Agora cannot be detected reliably.

6. **The window.** After the kind and folder are chosen, the start window shows **New session** (default, selected) and, for a kind
   with `sessions`, an **Earlier sessions** list (title or time, "2 h ago", the badges of decision 5). The list loads on demand and
   failures show the error code's sentence, never block a new start. TUI: the same list in its start dialog. UI words follow
   `docs/ux/visual-language.md`; no internal terms ("native session id" is "conversation").

## Consequences

- Schema (append only): `AgentSessions`, `AgentSessionsResult`, `NativeSession`, `NativeSessionOpenState`, `AgentLaunch.resume_session_id`
  (11), `AgentKind.sessions` (12), `CommandRequest` 188, `CommandOk` 85, capability `agent.sessions.v1`, `directory-action-v6` and its
  fixtures, error codes `agent.session_not_found`, `agent.session_in_use` (with `locales/en`, `locales/tr`).
- Manifest spec: `[sessions]`, `[resume] settings`, engine bump; claude-code and codex manifests; WrongStack after step 1.
- Node: the bounded reader (shares `session_files`), the ledger match, the launch path; tests with `agora-fake-agent` and fixture
  session files (no real agent data), including a picked id that vanished, one in use, one in another account, one in another folder.
- Hub: routing, capability check, refusal for members and viewers (`auth.forbidden {action: AgentSessions}`).
- Web and TUI: the list in the start window; screenshots in both themes.
- Threat model row T113: *a session list shows conversation titles; a picked id launches a CLI with it*. Mitigations: owner device
  only, signed per request, never stored by the hub, bounded reads, ids must pass `argv_safe` and appear in the node's own list, no
  cross-account or cross-folder resume, no fallback.

## Steps

1. Check on current CLIs: Codex resume file behaviour; which launch flags each kind accepts with its resume argv; WrongStack's store.
2. Schema, signing fixture, error codes (after the maintainer's OK).
3. Node: manifest section, reader, list command, launch path, ledger match.
4. Hub routing; web start window; TUI.
5. Docs: `docs/specs/protocol.md`, `docs/specs/agent-manifest.md`, threat model, changelog fragment.

## As built (2026-12-05)

Where the build differs from the text above, by choice:

- **No engine bump.** Older engines ignore an unknown top-level table, so a manifest with `[sessions]` still loads on them, without the
  list; `min_engine` stays as it was.
- **Manifest shape.** The title is `title = true` (the person's first message by the kind's `[reply]` rules) with `title_skip`, not a
  `select`/`text` table. Options and settings follow a picked session's `[resume] argv` only with `[sessions] launch_args = true`, not
  `[resume] settings` (`docs/specs/agent-manifest.md`).
- **Held means any agent of the node.** Besides a running or `still_running` agent, one a restart left `interrupted` also holds its
  conversation (its own Resume brings it back), so a pick of it is refused with `agent.session_in_use`.
- **Separate worktree.** A start that picked a conversation never takes a separate worktree (the conversation belongs to its folder);
  the window disables the choice and the node refuses it as `agent.session_not_found`.
- **Verified where it runs.** The list and a picked start are verified in the node's command handler, on every path: through the hub
  and on the node's own socket alike (decision 3's "unsigned path gets no such field"), so each signature is spent once; neither
  takes a cached answer of the socket's idempotency keys.
- **One account from list to start.** The start uses the account the conversation was found in, even if the kind's chosen account
  changes in between; a list resolves the account without the start's side effects (no account audit row, no folder move).
- **Never a new conversation, after a restart too.** The session ledger marks an agent started on a picked conversation, so a resume
  that fails at once is never replaced by `[resume] fresh_argv`, also after the node restarts. The mark is written before the start is
  answered. A resume the person makes on a new conversation clears it.
- **Hub.** Both commands are forwarded only from the unscoped owner (`auth.forbidden` with the command's name otherwise), which also
  covers an owner limited to projects.

- **WrongStack (2026-12-13, t-6786).** `[sessions]` is in its manifest, from step 1's facts checked on WrongStack 1.8.10: a session is
  `~/.wrongstack/projects/<project>/sessions/<day>/sess_<id>.jsonl`, whose first line `session_start` has `id` (with the day, such as
  `2026-12-06/sess_01M9…`) and `checkout` (the folder); `wstack --resume` takes that id with or without its day and appends a
  `session_resumed` line to the same file (no new file), checked in setup mode with a scratch `WRONGSTACK_HOME`. The node puts only
  ids of letters, digits, `.`, `_` and `-` on a command line (ADR-0060), so `[sessions] id_after = "/"` (engine 36) lists the
  part after the day, `sess_01M9…`; the check itself is unchanged and judges the result. No `launch_args`: the options of a new launch
  were not checked with `--resume`.
- **A conversation the tool moved while it ran** (t-12337, t-15542, 2026-12-26). Claude Code may go on in a new file whose lines keep the
  id the conversation began with, while `--resume` takes a file's name. With `[sessions] id_filename`, the row's id is the file's name when
  that is an id, so continuing it brings the part after the move too. There is still one row: the earlier file, which ends at the move, is
  left out. When the earlier file was written to after the move, both are listed, since each goes on by itself. An agent that runs the
  conversation holds it under either id.
  Known limit: when the conversation was continued once more from its first file and that one moved as well, two later files name the same
  first conversation; only the newer is listed.

## Open questions

- Decision 4: (a), (b) or (c)?
- Should a picked session that is `recent` (decision 5) need a second click to confirm? (Proposed: no, a warning is enough.)
- 50 rows enough, or a "show older" page? (Proposed: 50, paging later if asked.)

## Status of the build (2026-12-13, t-6792)

Corrections to text above, found by the ADR sweep 0100-0176 (`docs/reviews/2026-12-12-adr-sweep-0100-0176.md`); no decision is changed.

- The open questions at the end were settled when the ADR was accepted: the Status text says their proposed answers stand (option (a), an 80-character title, owner-only, 50 rows).

## Amendment A. Pick an earlier ACP session (t-12404, 2026-12-21)

**Status: Accepted** (the maintainer, 2026-12-25: option A). Built in t-15493: engine 54 `[sessions] format = "document"`, the bridge's
`--strict-resume`. Not built: a hold by a WrongStack run outside Agora is not looked for (whether WrongStack leaves a sign of one was not
checked); such a session is listed, and its load is WrongStack's to answer.

### A. Read files on the node (recommended)

WrongStack's ACP server writes `<projectDir>/acp-sessions/<id>.json` and an index. The terminal kind's
`sessions/<day>/sess_*.jsonl` cannot find them. A session is one compact JSON object without a final newline.
It includes replay history and can exceed the reader's 64 KiB head. The writer sets no byte ceiling
(WrongStack b57f690c5d, `packages/acp/src/agent/session-store.ts`, `save`). Today's reader discards an
unterminated line even in a small file.

Measured on the released WrongStack 1.8.20 (t-13187, 2026-12-22; Linux, no network, a stand-in model, an empty
`WRONGSTACK_HOME`): four turns with long answers made a file of 1.4 MB. Its keys come in the writer's order,
`id cwd modeId configOptions createdAt updatedAt title ... history`, so everything the list needs stood in the first
1.3 KB, and `title` is the person's first prompt. `session/load` replayed the conversation and it went on; an
unknown id answered error -32002 and opened nothing.

1. Allow an engine-gated `[sessions]` file source on a `[structured] acp` kind using the built-in bridge,
   without a terminal `[resume] argv`. Keep other adapters out. Start with `wrongstack-acp` and
   `{config_dir}/projects/*/acp-sessions/sess_*.json`. Use the same resolved root as the launch (normally
   `~/.wrongstack`), including the account override. If the root cannot be matched, omit the list. Exclude
   the index and temporary files. Require a safe id matching the filename and an exact folder match on
   `cwd` using the existing canonical path checks. Reject ambiguous ids.
2. Add a single-document JSON mode that reads only the head of each file, as the line mode does. Take the
   top-level strings `id`, `cwd`, `createdAt` and `title` in whatever order they come, and stop at the first
   of: all four found, the key `history`, or 256 KiB (a long model list may stand before `createdAt`). The
   limit counts from the start of the file. Without `id` and `cwd` by then the file is left out; without a
   whole title (a very long first prompt) it is listed with its date. Keep file mtime for ordering, and the two-second, 1000-file
   and 50-row limits. Clean and cut the title as today, show it only as plain
   text, and never send anything else of the file. The conversation itself is never read, so a long one is
   listed like a short one. Beside an empty list the window still says that sessions kept in another storage
   folder are not found. Test a changed key order, a head over the limit, a cut file, and a key named `cwd`
   inside `configOptions`.
3. No wire schema change. Reuse `AgentKind.sessions`, signed owner-only `AgentSessions`, `NativeSession`
   and signed `AgentLaunch.resume_session_id`. Recheck the file, account and folder at start. Refuse a
   separate worktree. Check and reserve the id under the start lock, with file and process I/O outside it.
   Change `keeps_sessions` and the structured start path, which currently rejects every pick.
4. Start the bundled bridge in a local strict mode for picks and their restarts. Pass the id through
   the existing `resumeSessionId`. Require `loadSession` at initialization and call `session/load` with that
   exact id. Missing capability, missing file or failed load must never open `session/new`. Record the
   picked id and mark in the ledger before reporting success. Cover these failures, held ids, changed
   accounts and folders, and size boundaries with fixtures and a fake ACP server.

### B. Ask a running program (deferred)

For a kind without readable files, such as a future OpenCode or Antigravity integration if its store requires
this, an explicit action would start a confined bridge and server solely to list, with startup, login and
network costs. Require advertised list and load support, bound pages and lifetime, then stop the process.
This needs a separate signed operation, new request and result messages and bridge support. Defer until a
kind demonstrates the need.

**Maintainer decision.** Approve option A for WrongStack ACP: the list read from the head of its files, and strict loading?

Changed 2026-12-22 (t-13187), still Proposed: point 2 read whole files up to 1 MiB before, which would have left out the measured one.
