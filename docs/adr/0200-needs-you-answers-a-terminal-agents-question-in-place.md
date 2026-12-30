# 0200. Needs you answers a terminal agent's question in place
Status: Accepted 2026-12-21 (the maintainer, about 14:35, relayed by agent-224: "önerilerine evet"), all six questions as recommended,
the schema included (his explicit schema OK). Building starts after the 0.3.91 tag: layer 1 (Allow and Deny for permission prompts, no
schema) first, after the real-version checks; the schema step and each later layer are separate steps, each read by agent-249 before
its push.
Date: 2026-12-21
Task: t-12267

Proposed by gmktec-ubuntu/agent-62 for the project leader (agent-224), from the maintainer's ask of 2026-12-21, about 14:10: "In Needs
you, for agents running in a terminal: find everything needed without going to the terminal, show it on screen, let me approve or give
feedback, then hand it back to the terminal/agent. Research it thoroughly." Research and design only: nothing is built before the
maintainer's word, and the schema part needs his explicit OK. agent-249 reads it.

It would change accepted decisions, each named where it is touched:
- [ADR-0118](0118-a-terminal-agent-can-report-its-own-state-through-its-mesh-socket.md) decision 7 ("a report never approves") and
  decision 9 (the hook command "prints nothing");
- [ADR-0190](0190-a-host-protocol-for-terminal-agents.md)'s "`approval_*` events never carry the decision".

It keeps [ADR-0020](0020-approval-authority.md) (the person signs, the node verifies), [ADR-0028](0028-approval-signature-scheme.md)
Amendment A (sign the detail that was read), [ADR-0101](0101-a-structured-agent-can-be-allowed-always-for-its-session.md) (Allow always), [ADR-0041](0041-signed-routed-commands.md)
(typing grants) and [ADR-0117](0117-screen-detection-confirms-idle-keeps-blocked-and-reads-anchored-regions.md) (live bottom only).

## Context

### What Needs you does today

Needs you answers only what the **node itself** raised as an approval (`ApprovalRequested`). That covers three things:
- an ACP or adapter agent's tool permission;
- a start;
- a switch to a mode that skips asking.

The window draws such a request as a card with the following parts:
- a title from a closed list of tool words;
- the ask, shown whole with hidden characters written out;
- edits shown as lines;
- "In its own words" for the always label;
- Deny / Allow always / Allow, or Review when the text is long.

The answer is a device-signed `ApprovalResolve` that the node verifies against its own record (`apps/web/src/shell/NeedsRequest.tsx`,
`components/ApprovalRequest.tsx:86-112`, `App.tsx:778-829`, `schema/agora/v1/commands.proto:652-680`).

A **terminal agent** waiting on its own prompt gets no card.
- Home lists it as a row that opens the agent (`shell/HomeQueue.tsx:98-101`).
- The attention dialog skips it (`net/attention.ts:48-57`).
- The phone's bar offers "Open" (`phone/Phone.tsx:341`).
- The person answers in the terminal, as ADR-0118 decision 7 says.
- ADR-0168's context line "A terminal agent's approvals already show as request cards" (`0168:30`) does not match the code: there
  is only that row.

### What reaches the node, per kind

The live bottom is the region the rules read (ADR-0117); nothing reads the viewport. "Kept" is what reaches the wire today.

| Kind | Waiting states | Structured source | What the source holds | Kept today |
|---|---|---|---|---|
| Claude Code (L1 + hooks) | permission prompt, question menu (AskUserQuestion), plan approval, confirm dialogs, trust prompt (`claude-code.toml:251-303`) | `PermissionRequest` and `Notification(permission_prompt)` hooks → `blocked` (`:169-176`); transcript `tool_use` records (ADR-0168) | `tool_name`, `tool_input`, `permission_suggestions`; `message`, `notification_type` (`docs/reviews/2026-11-30-claude-code-hooks-macos.md:27-31`) | the word `blocked` (`crates/agora/src/reportcmd.rs:83-91`) |
| Codex (L1 + hooks) | permission prompt, MCP tool approval, queued questions, hook review, trust (`codex.toml:251-333`) | `PermissionRequest` → `blocked` (`:222-247`); no hook for queued questions | `tool_name`, `tool_input.command`, `tool_input.description` (`docs/reviews/2026-12-06-codex-hooks-macos.md:30-33`) | the word `blocked` |
| WrongStack (L1; host mode) | approval `[y]es [n]o`, startup question, menus (`wrongstack.toml:168-199`) | host events `approval_request`, `input_request` (`crates/agora-node/src/host_events.rs:17-29`) | the event word only (ADR-0190) | the word `blocked` |
| Antigravity (L1) | permission prompt, trust, confirm (`antigravity.toml:55-96`) | screen only | n/a | the screen rule's `blocked` |
| ACP kinds (L2, ~43 kinds) | `session/request_permission` | the ACP request (`crates/agora-adapters/src/acp/agent.rs:353-451`) | title, kind, `rawInput`, every option | `action` (4 KiB), `detail` cut at 300 B (`acp/mod.rs:66, 378-387`), first allow-once / always / reject-once ids; other option names dropped; any other client request (elicitation) answered `-32601` (`agent.rs:453-457`) |
| L3 adapters | `approval/request` | adapter protocol (`docs/specs/adapter-protocol.md:62-68`) | action, detail, scopes, always label | all of it; no question message exists |

Three things are notable:
- A screen rule's `rule_id` (`permission_prompt`, `question_menu`, …) is known on the node but never reaches the wire. The
  wire's `AgentStateChanged` is `{agent_id, state, reported}` (`events.proto:464-469`).
- No structured source covers Claude Code's question and plan menus, Codex's queued questions or any Antigravity menu: only the
  screen sees them.
- Claude Code's transcript probably holds the `AskUserQuestion` or `ExitPlanMode` `tool_use` before its menu shows (inferred,
  unchecked). ADR-0168 keeps the transcript out of detection and approvals.

### How an answer can go back, per kind

| Kind | Used today | Exists in the agent, unused |
|---|---|---|
| Claude Code | keys into the PTY (`TerminalInput`, a typing grant where the policy asks) | the `PermissionRequest` hook's stdout: `hookSpecificOutput.decision {behavior: "allow"\|"deny", message, interrupt, updatedInput, updatedPermissions}`; `PreToolUse` with `permissionDecision` and `updatedInput` (how `AskUserQuestion` and `ExitPlanMode` are answered); an `Elicitation` hook for MCP elicitations. Command hooks may block for up to 600 s by default (Claude Code's hooks reference, https://code.claude.com/docs/en/hooks.md, read 2026-12-21) |
| Codex | keys into the PTY | `PermissionRequestDecision` and `PreToolUsePermissionDecision` (`docs/reviews/2026-12-03-codex-hooks-linux.md:40-41`) |
| WrongStack | keys into the PTY (not in host mode) | nothing yet: host events carry no content and take no answer |
| Antigravity | keys into the PTY | n/a |
| ACP / L3 | `ApprovalResolve` → `approval/resolve {approved, scope}` → one captured option (`acp/node.rs:268-300`) | the other options, by name; ACP carries no free text back |

The node controls the hook command, so it controls what the command prints.
- It is `agora agent report`, written as a command hook with `timeout: 5` (`crates/agora-adapters/src/inject.rs:675`).
- It prints nothing for these events and exits 0 within 2 s. ADR-0118 decision 9 and `inject.rs:389-391` say so on purpose, so
  that "a hook can never block or allow a tool".
- A long, bounded, blocking hook whose stdout the node writes already exists: the `Stop` "stand", which prints `decision: block` and
  waits up to 1800 s on Codex (`inject.rs:712-719`).

### What the window would need to show

For each kind of question, the window needs these parts:
- **Permission:** the tool and its exact input (the command, the file and its diff, the URL), the agent's own description of it
  (`tool_input.description`, Codex and Claude Code's Bash), and the always-option label if one is offered.
- **Question (AskUserQuestion):** the header, the question text, the options with their descriptions, single or multi-select, and a
  free "something else" answer.
- **Plan:** the plan text, then Approve or "Keep planning" with what to change.
- **Menus seen only on screen:** the node's rendering of the matched region, as text.

The actions are Allow, Allow always (when offered and policy permits), Deny with optional feedback, pick an option, approve a plan, or
send it back with feedback. "Open terminal" is always there.

The phone shows the same card. The rules for agent text hold: it is untrusted, drawn as text, with hidden characters shown, and
Allow appears only when the whole text was shown (T44, T49, T51).

## Options

**A. Keys into the PTY from a manifest "prompt grammar"** (every L1 kind).
- How it works: the manifest gives each blocked rule an anchored region for the question and options, and a key sequence for each
  answer. The window shows the region and offers its answers. The node types the keys under a typing grant, after a second look that
  the same rule and the same region hash still show (T95).
- For: one mechanism for every terminal kind, with no help from the tool.
- Against:
  - the question is screen text written by the agent;
  - the keys are guessed per release (WrongStack's and Claude Code's menus changed case and words between versions,
    `claude-code.toml:266-271`);
  - a wrong key answers a different question;
  - it races the person typing;
  - "Allow always" is whatever row 2 means in that release;
  - feedback is typed text into a dialog whose free-text row may not be selected.

**B. Hooks first** (Claude Code and Codex, which have decision hooks).
- How it works:
  1. The hook command takes `tool_name`, `tool_input` and `permission_suggestions` from its stdin.
  2. It hands them to the node on a new **request** line (not the state report).
  3. It waits for the answer, bounded.
  4. The node raises a real `ApprovalRequested`, rendered by the node from that input.
  5. The person answers with a signed `ApprovalResolve`.
  6. The node verifies it and writes the decision JSON to the waiting hook, which prints it and exits.
- AskUserQuestion and ExitPlanMode are answered the same way through a `PreToolUse` hook matched to those tool names. The answer is
  `allow` with `updatedInput` holding the chosen labels for a question; a plan is approved with `allow`, or refused with `deny` and
  the person's words.
- For: the request is the tool's own structured input, not screen text. The answer goes through the tool's documented door. Allow
  always maps to the tool's own `permission_suggestions` entry. Feedback goes back as the documented `message` or `reason`.
  Confirmation is the next hook (`PostToolUse` → working).
- Against:
  - two kinds only;
  - a hook may wait at most the tool's hook timeout;
  - it changes two accepted decisions;
  - a changed Codex hook command makes every machine review Codex's hooks again (`codex.toml:209-212`);
  - several behaviours are unchecked on a real version (below).

**C. Host protocol v3** (WrongStack). `approval_request` and `input_request` would carry the content (bounded), and the node would
answer on the same connection. It needs the WrongStack side, as ADR-0190 did, so it is asked for, not built here.

**D. Widen ACP.** Keep every option with its name and a longer detail (the full request is already one click away). ACP has no free
text in an answer, so "Deny with feedback" stays unavailable there. Elicitation stays unsupported until an ADR asks for it.

**E. Show, do not answer** (every screen-only state). The window shows the node's rendering of the blocked rule's region and
"Open terminal". The person reads the question where they are and answers in one tap at the terminal. Nothing is typed for them.

## Recommendation

Layered, in this order. Each layer can ship alone.


1. **B for Claude Code and Codex permission prompts** (the common case), only if check 1 shows that the tool's own dialog stays
   usable while the hook waits.
   - The hook asks the node and waits, bounded by the rules of "Autonomy" below. On no decision, the hook prints nothing and the
     tool's own dialog decides.
   - A person who answers in the terminal closes the card as "answered in the terminal". Which signals close it is given under
     "Races".
   - If check 1 shows the dialog hidden while the hook waits, layer 1 does not ship. The person at the terminal would wait for a card
     they are not looking at. The fallback is then A, limited to y/n dialogs under a typing grant (Question 5).
2. **B for Claude Code's AskUserQuestion and plan approval**, after checks 2 and 3.
3. **E for every other screen-only state** (Codex queued questions, Antigravity, WrongStack outside host mode, first-run menus):
   - the card names the kind of question from the matched `rule_id`;
   - it shows the node's text of that rule's region, read from the live bottom only (the invariant);
   - that text is agent-controlled screen text, drawn as text, with hidden characters written out and bounded;
   - it is never an approval, and its one action opens the terminal.
4. **D for ACP** with the next change that touches it.
5. **C asked of WrongStack's developer** through agent-224, as for ADR-0190.

**A is not recommended now.** If the maintainer later wants keys for screen-only kinds, it should be limited to:
- rules with explicit keys declared in the manifest;
- y/n-shaped dialogs only;
- a fresh match of the same rule and the same region hash just before typing;
- no keystroke from the person in the last 2 s;
- a typing grant.

## The answer, end to end (layer 1)

1. Claude Code is about to show its permission dialog and runs the node-written `PermissionRequest` hook. The hook's command is
   `agora agent ask --hook <binding>` (a new subcommand beside `agora agent report`), with the tool's stdin.
   - `<binding>` is a per-run value the node writes into that one hook entry. It names the installed hook, meaning the event and the
     matcher (see "The node derives the kind").
2. `agora agent ask` opens a connection of its own to the agent's socket, sends `agora/request_permission`, and waits. The message
   carries:
   - `{token, seq, hook: <binding>, tool, input, suggestions}`;
   - no kind;
   - `input` bounded at 64 KiB on the line;
   - `suggestions` holds the `permission_suggestions` entries.
3. The node checks the request and refuses it on any failure:
   - the token and ADR-0158 (only the agent's own processes);
   - the binding names a hook the node installed for this run;
   - the tool agrees with the binding's matcher;
   - at most one open request per agent;
   - the run's rate limit;
   - the "Autonomy" rules.
4. The node raises `ApprovalRequested`:
   - `action` from the tool word, which the window maps to a title;
   - `detail` is the node's rendering of `input`: a Bash command as it is, anything else as JSON. A command that begins with `{` stands
     inside its input's JSON, and an input with a key `allow_takes` stands under `request`, so neither reads as something else;
   - the card carries "asked by <agent>", as ACP's card does;
   - ALWAYS is in `scopes` only under the rules of "Allow always".
5. The window draws the existing card. A new **feedback** field on Deny comes with the schema.
6. The person answers, and the device signs (see "What the signature binds").
7. The node verifies the signature against its own record (ADR-0020, T51). Under the lock that keeps one answer per request, it
   checks that the card is still open ("Races"), then writes from its stored copy, never from a field of the resolve:
   - `{"hookSpecificOutput": {"hookEventName": "PermissionRequest", "decision": {...}}}`;
   - Allow is `{"behavior": "allow"}`;
   - Allow always adds `updatedPermissions` with exactly the stored entry whose rule text was signed;
   - Deny is `{"behavior": "deny", "message": <feedback>}`.
8. The hook prints it and exits 0. Then `PostToolUse` reports working, and the card resolves as "Sent".
   - If the tool still shows the same rule 5 s later, the card says it was not taken and offers "Open terminal".
   - `updatedInput` is never sent for a permission: the node never edits what the agent runs.

**A question (layer 2).** The request comes from the `PreToolUse` hook installed with the matcher `AskUserQuestion`. It carries the
`questions` array. The answer is the chosen indices plus an optional "something else" text.
- The node builds `updatedInput` itself, from its stored `questions`: it echoes them and adds `answers`, whose labels it takes by
  index from the stored copy.
- It never copies a field of the resolve into it. The only free text it carries is the signed "something else" text.
- It then writes `permissionDecision: "allow"`.

**A plan.** The request comes from the `PreToolUse` hook installed with the matcher `ExitPlanMode` and carries the plan text.
- Approve is `allow`.
- "Keep planning" is `deny` with the feedback as `permissionDecisionReason`, if check 3 confirms Claude Code shows it to the model.

## Rules the design depends on

**The node derives the kind.** The kind (permission, question, plan) and the output's shape both come from **which installed hook
asked**, never from the request:
- the output's shape is `PermissionRequest` with `decision`, or `PreToolUse` with `permissionDecision` and `updatedInput`;
- the binding and the tool name are checked against a closed table:
  - `PermissionRequest`, any tool → permission;
  - `PreToolUse` matched exactly `AskUserQuestion` → question;
  - `PreToolUse` matched exactly `ExitPlanMode` → plan.
- The node writes `PreToolUse` hooks for those two tool names only, and answers `allow` only for them. Every other tool keeps the
  ordinary permission path.
- A tool the person's own settings deny stays denied: Claude Code evaluates deny rules after a hook's `allow`.
- A request whose binding is not one the node installed for this run, or whose tool disagrees with it, is refused. It is never shown
  as an approval; it is counted in `agora doctor`.
- **The binding is not a secret.** It sits in the settings file the node wrote and in the hook's command line. The token is in the
  agent's environment. Any process in the agent's tree (the model's own shell) can read both and send a request with a valid
  binding. The check keeps the output's shape honest and stops a clumsy forger; it does not prove the tool asked.
  "A forged request" under the security notes says what does protect the person.

**Only text shown whole can be allowed.**
- The card's limit for text shown whole is measured on the `detail` the signature covers. It is the same limit `decidableInline`
  uses today for ACP, with Review for longer text up to the full-request view's bound.
- If the input was cut, or is longer than that bound, the card offers only Deny and "Open terminal": a cut command is not the
  command the tool will run.
- The same holds for a question's text and options, and for a plan.

**Allow always** is the widest answer here, so it is narrow:
- (a) **A closed set of shapes.** The node accepts only `permission_suggestions` entries that add a rule for the same tool the
  request names (`addRules` with that tool's name and a pattern). Every other entry is refused as "not offered": a mode change
  (`setMode`, such as bypass or accept edits), added directories, or a rule for another tool. With none left, there is no Allow always.
- (b) **The rule text is shown whole.** The card shows the exact rule pattern, and the signature binds `sha256(rule text)`. The
  person signs what they read, not an index.
- (c) **Policy at both ends.** The node's `skip_permissions` policy (`forbid`, `confined_only`; T60) is checked when the request is
  raised and again when the resolve arrives.
- (d) **Agora keeps no standing grant.** The rule is kept by the tool (`updatedPermissions` goes into Claude Code's own session), as
  ADR-0101 says for ACP. The node never answers a later request by itself because of an earlier Allow always.
  - If a later change makes the node keep one, it may apply only to a later request from the installed hook whose tool and rule text
    match the signed one exactly.
- `AgentAlwaysAllowed` is written only after the answer was printed to the requester. A forged requester can make that record (and
  the "Asks less" chip) say something the tool never got: a display error, named among the residuals.

**Autonomy** (the invariant: agent execution never depends on a live hub).
- The node answers the hook **at once with no decision** when it knows no one can answer:
  - the hub is unreachable;
  - no client that can sign is connected for this agent's owner;
  - the machine's policy needs something the window cannot give.
  The tool's own dialog then shows at once, as today.
- Otherwise the hook waits at most the card's expiry, which is the node's approval expiry and at most the hook timeout the node
  writes into the file. With a 60 s first grace, the node gives up early if no window has shown the card by then.
- A hook is never held past that, and a node restart ends every waiting hook with no decision.

**Races, and the late answer.**
- The card closes, and no answer is printed afterwards, on the first of these:
  - the hook's own wait ends;
  - a `PostToolUse` or `Stop` for this run;
  - the screen leaving the matched rule after the request;
  - a terminal keypress while the request is open (input reaches the node first, so it knows).
- At print time, under the same lock as "one answer per request", the node checks that the card is still open. A signed Allow that
  arrives after the person answered in the terminal is never printed; it is answered `answered_elsewhere`. `expired` covers only the
  hook giving up.
- Claude Code can have more than one tool call waiting (subagents, parallel tools).
  - At most one request is open per agent, so a second one falls back to the tool's own dialog at once.
  - The open card then says another question is waiting in the terminal.

## What the signature binds

`agora-approval-v3`, in the manner of ADR-0028 Amendment A. ES256 over the domain string and these fields, in order:
1. the request id;
2. the node id;
3. the agent id;
4. the kind, as the node stored it;
5. the decision;
6. the scope;
7. `sha256(detail)`;
8. `sha256(feedback)`, empty when none;
9. for Allow always, `sha256(rule text)`;
10. for a question, `sha256` of the stored `questions` set in its canonical encoding, the `chosen` indices, and
    `sha256(something-else text)`.

The node verifies v3 only for a request it raised with the new fields. A node that knows only v2 refuses v3, and the window sends v3
only when the node announces the capability. A replayed index list cannot answer another question, because the `questions` hash and
the request id differ.

## Schema (needs the maintainer's explicit OK)

The schema change is additive only, behind a capability `needs_you.answer_v1`. An older window never sees the new kinds.
- `ApprovalRequested` / `ApprovalSnapshot` gain these fields:
  - `question_kind` (permission | question | plan);
  - for a question, repeated `QuestionItem` `{header, text, multi, options [{label, description}]}`;
  - `feedback_allowed`;
  - `always_rule` (the rule text shown for Allow always).
- `ApprovalResolve` gains `feedback` (bounded, 2 KiB), repeated `chosen` (indices per question) and `other_text`, signed under
  `agora-approval-v3`.
- For layer 3, a new message `AgentWaitShown` would carry the blocked rule's id and the node's region text, rather than a change to
  the published `AgentStateChanged`.

The smallest first step needs no schema change: layer 1 with **Allow and Deny only**.
- These are signed under v2, which already binds `sha256(detail)`.
- Allow always (rule text), feedback, questions and plans follow with the schema.

## Security notes

- **Who decides.** Only a signed `ApprovalResolve` verified on the node answers.
  - Mesh content cannot reach the request or the answer (T4).
  - The hub only relays and cannot widen node policy (ADR-0020).
  - T55 (a compromised hub page signing with the device key) is unchanged, not widened: the same key already answers ACP permissions.
- **What the request is.** It is the agent's own tool input: untrusted text, drawn as text, with hidden characters shown and bounded.
  Allow appears only for text shown whole, after a 600 ms dwell, never while typing (T44, T49, T51).
- **A forged request.** A process in the agent's tree that is not the tool, such as a shell the model runs, can read the binding and
  the token and send a request with a valid binding, its own `tool`, `input` and `suggestions` (the binding is no secret; see "The
  node derives the kind"). What protects the person:
  - the card shows the tool input whole and, for Allow always, the exact rule text whole;
  - the person signs the hashes of what they read;
  - the node writes only from its stored copy;
  - the output reaches only the process that asked, so no dialog of the real tool is answered by a forged request. What a forger
    receives (an allow, a rule text) is nothing it could not already do from inside the agent's tree with the same user's rights, and it receives no tool's
    permission;
  - Agora keeps no standing grant from it ("Allow always" (d));
  - a binding that is not installed, or a tool that disagrees with it, is refused.

  **The residual, named.** A model that can run commands can put a plausible approval card in front of the person, Allow always
  included (narrow shape, rule shown whole). It can use that for approval fatigue, or to get a habit of Allow before a real dialog.
  It can also make `AgentAlwaysAllowed` show a rule the tool never got.
  - This is bounded by one open request per agent, the rate limit, ADR-0158's process check, "asked by <agent>" on every card and
    the closed shape set.
  - It is not eliminated. Authenticating the hook process itself (a per-invocation nonce over a private channel, not argv or the
    environment) is Question 6.
- **Allow always** is narrow, shown whole, signed by its text, and checked against policy at both ends ("Allow always").
- **Feedback** is the person's own words going to the model: the same class as a prompt, signed with the answer, bounded, plain text.
- **Autonomy and races.** No hub, window or signer means no wait. A late answer is never printed. The tool's dialog is the fallback
  ("Autonomy", "Races").
- **Supersedes, narrowly.**
  - ADR-0118 decision 7: "a report never approves" stays true of the report. The new request line asks, and only a signed resolve
    answers.
  - Decision 9's "prints nothing": the hook prints only what the node verified.
  - ADR-0190: unchanged until layer C.
  - When this is accepted, 0118 and 0190 each gain a one-line "see ADR-0200", in the same commit as the threat model's new rows.
- **Threat model rows to add:**
  - the request line: forged or oversized requests, a binding mismatch;
  - a hook held open to stall the agent: bounded by "Autonomy";
  - a forged card aimed at the person;
  - Allow always's shape: mode changes, directories, other tools refused.
- **`AgentPrompt` into a blocked terminal agent** types text and Enter whatever the screen shows (`images.rs:180-235`). ADR-0145:16-18
  notes that Enter "can answer" a question. That is a separate hazard, for follow-ups.

## Checks needed on real versions before the build

The task forbids real agents in this research. These checks are for the build, with the maintainer's OK, as the hook checks of
ADR-0118 decision 9 were:
1. Claude Code, while a `PermissionRequest` hook waits:
   - does the dialog show, and does a keypress there win?
   - on hook timeout or an empty print, does the dialog decide?
   - The hooks reference is silent on both. Layer 1 depends on the answer.
2. Claude Code, `AskUserQuestion` answered by `PreToolUse` `allow` plus `updatedInput.answers`:
   - the exact `questions` and option field names;
   - multi-select;
   - the free-text row.
3. Claude Code, `ExitPlanMode`:
   - its input (the plan field);
   - whether a `deny` reason reaches the model as feedback.
4. Claude Code, the `permission_suggestions` and `updatedPermissions` entry shapes. The reference names them but not their fields, and
   the closed set of "Allow always" is written against them.
5. Codex:
   - the `PermissionRequestDecision` shape;
   - whether `PermissionRequest` fires for MCP tool approvals;
   - the cost of the hook review when the hook command changes.

## Questions for the maintainer

Answered 2026-12-21: yes to all six, as recommended.

1. **Direction:** hooks-first structured answers for Claude Code and Codex (layers 1–2), show-only for screen-only states (layer 3),
   and no typed keys for now (A not taken)? Recommended: yes.
2. **Schema:** the additive fields and the `agora-approval-v3` domain above, behind `needs_you.answer_v1`? Recommended: yes, with
   layer 1's Allow and Deny shipping first without them.
3. **Codex:** accept one more hook review per machine when its hook command changes? Recommended: yes, folded into the next Codex
   manifest change.
4. **Real-version checks** 1–5 with a real Claude Code and Codex, as decision 9's checks were run? Recommended: yes, before layer 1.
5. **If check 1 shows the dialog hidden while the hook waits:** A (y/n keys under a typing grant, with the limits above) for
   permissions instead of B? Recommended: yes, for y/n dialogs only; otherwise permissions stay at the terminal with layer 3's card.

6. **Authenticate the hook process?** A per-invocation nonce handed to the hook over a private channel would let the node tell
   the tool's own hook from a forger in the agent's tree. It costs one more node-to-hook mechanism per OS. Recommended: out of scope
   for now, because what a forger gains is the residual named above. Revisit if cards are ever answered without the person reading
   them.

## Consequences

- A Claude Code agent's permission, question or plan is answered from Home, the side panel, the attention dialog or the phone, with
  the same card and signature as an ACP request. The terminal stays the fallback, and nothing is ever typed for the person.
- Codex's questions are not answered from the window by this record: see Amendment A, item 2.
- Screen-only questions are named and shown, and answered at the terminal.
- The node gains one request line, one subcommand and a bounded blocking hook. The window gains a feedback field and question and plan
  layouts. Locales gain the new card strings.
- ADR-0168's context line on request cards is corrected in its own commit (follow-ups).

## Build notes

### The real-version checks (t-12280, 2026-12-21)

Run on gmktec under the maintainer's yes to Question 4, by agent-224's rules:
- a scratch HOME and project, and a throwaway session;
- the login copied into the scratch HOME, mode 600, and deleted after;
- no history read;
- Claude Code on haiku, Codex at low effort, smallest prompts;
- a logging hook given only through the run's own `--settings` or `-c`, and a clean environment (no `AGORA_*`).

Claude Code 2.1.353 and Codex 0.179.0, Linux.

1. **Claude Code, while a `PermissionRequest` hook waits.**
   - The dialog shows while the hook waits. It was on screen 3 s into an 8 s wait and still there after the hook returned nothing.
   - An empty print leaves the dialog to decide.
   - The dialog stays and decides when the hook runs past its `timeout` (12 s timeout, 30 s sleep).
   - A keypress in the dialog acts at once, before the hook ends. A hook that would have printed `allow` 6 s later never printed: it
     was ended, and the command did not run. Corrected by the layer 1 smoke below: the key decides at once and the hook's later
     answer is not used, but the tool does not end the hook. It stays open until the tool exits, so the card is closed by the node
     (the typed key, or an `end` event), not by the hook going away.
   - A hook `allow` that comes while the dialog shows closes the dialog and runs the tool. The transcript then reads "Allowed by
     PermissionRequest hook".
   - So layer 1 holds for Claude Code, and Question 5's fallback is not needed there.
   - Also: 2.1.353 starts in **auto** permission mode unless told otherwise. It approved the same command itself, and no
     `PermissionRequest` fired. Fewer prompts reach Needs you in that mode; the card applies in `default`.
2. **`AskUserQuestion`.**
   - `tool_input.questions[]` is `{question, header, options[{label, description}], multiSelect}`.
   - A `PreToolUse` hook answered both questions with `permissionDecision: "allow"` and `updatedInput {questions, answers}`, and the
     menu never showed. `answers` maps each question's text to a string.
   - A free text that is no option ("Green") was taken.
   - A multi-select answer is the labels joined by ", " ("Apple, Pear").
   - The model repeated both answers.
3. **`ExitPlanMode`.**
   - `tool_input` is `{plan (markdown), planFilePath}`.
   - A `PreToolUse` `deny` with `permissionDecisionReason` reached the model as feedback: it wrote a new plan for q.txt "per user
     feedback".
   - When `PreToolUse` printed nothing, `PermissionRequest` fired for `ExitPlanMode` too, and the plan dialog showed.
4. **Suggestions.** `permission_suggestions` entries are:
   - `{type: "addRules", rules: [{toolName, ruleContent}], behavior: "allow", destination: "localSettings"}`;
   - `{type: "addDirectories", directories: [...], destination: "session"}`;
   - `{type: "setMode", mode: "acceptEdits", destination: "session"}`.

   For `python3 -c "…"` the rule was the **exact command**. The dialog's own row said "don't ask again for: python3 *", so the card
   must show the rule text, not the dialog's words.

   For `touch` and `mkdir` only `addDirectories` and `setMode` were offered, so under "Allow always" (a) no Allow always is offered
   there.

   Allowing with the `addRules` entry wrote it to the **project's `.claude/settings.local.json`**. That is a file in the agent's
   folder that outlives the run, not the session; the next identical command was not asked. ADR-0101's "the tool keeps it" holds,
   but for longer than a session.
5. **Codex.**
   - `PermissionRequest` stdin has `tool_name`, `tool_input {command, description, sandbox_permissions}`, `session_id`,
     `turn_id`, `permission_mode`, `cwd` and `model`.
   - The decision is the same shape as Claude Code's: `hookSpecificOutput.decision {behavior: "allow" | "deny", message}`. A deny
     shows in the TUI as "Blocked by hook" with the message, and the command did not run. An allow ran it.
   - **Unlike Claude Code, Codex shows no dialog while the hook waits.** The screen reads "Working · Running hook". The approval
     dialog appeared only after the hook returned nothing (an 8 s wait, for an MCP tool).
   - MCP tool approvals do fire `PermissionRequest` (`tool_name` `mcp__<server>__<tool>`, empty `tool_input`). Their dialog offers
     Allow, Allow for this session, Always allow and Cancel.
   - Hook trust is kept per event as `hooks.state."/<session-flags>/config.toml:<event>:0:0".trusted_hash`, by content. The same
     command at the next start asked nothing. A changed command (one added argument) brought "Hooks need review" again, as Question 3
     expected.

**What follows for the build.**
- Layer 1 goes ahead for **Claude Code** as written.
- For **Codex**, a waiting hook hides the dialog from the person at the terminal, which is exactly the case Question 5 asked about
  (there for Claude Code). Codex's hook must not wait. Until the maintainer decides between y/n keys under a typing grant, or
  layer 3's show-only card, Codex stays at its terminal.
- Allow always writes a lasting project file. Whether the node may narrow the entry's `destination` to `session` before writing it
  is not yet checked on a real version.
- The deny reason reached both models, but Claude Code's model doubted its source when the wording did not read as the person's. The
  card's feedback goes back as the person's own words, prefixed by the node with one fixed line naming the person.

## Amendment A: what the checks change (t-12280, agent-249's read of the build notes)

These narrow the decision above; they widen nothing.

Status: Accepted. The maintainer, 2026-12-21, about 15:55, relayed by agent-224: "önerilerine evet". His answers:
- (A) Codex gets the show-only card and Open terminal, with no keys.
- (B) Allow always lasts only the session: `destination: "session"`, after its real-version check. A rule that outlives the session
  is a separate, later decision.

1. **Allow always lasts longer than a session in Claude Code.** The suggestion's `destination` is `localSettings`: allowing it
   wrote the project's `.claude/settings.local.json`, which outlives the run, the agent and the node's policy.
   - (a) **The node does not copy `destination` from the stored entry.** It writes the entry itself, with
     `destination: "session"`, and the card says "for this session". The signed rule text and its hash cover exactly what the node
     writes.
   - The session shape is documented but not yet checked on a real version. The first build step checks it. Until it holds, layer 1
     offers no Allow always at all.
   - (b) **A lasting rule needs a separate decision.** It would be written to the person's project and outlive the agent. If the
     maintainer ever wants it, it is a separate, louder answer with its own words on the card.
   - (c) **The card shows the rule the node will write.** That is the suggestion's `ruleContent`, which was the exact command
     (`python3 -c "open('b1.txt','w')"`). The dialog's own row reads "don't ask again for: python3 *". The node writes the
     suggestion's `ruleContent` as given and never a wider one, and the card never repeats the dialog's wording.
2. **Layer 1 is for Claude Code only.**
   - Codex shows no dialog while its hook waits, so a Codex hook must not wait at all, and no Codex answer path is promised here.
   - For Codex permissions the maintainer chose E: the card shows the question and opens the terminal, and no keys are typed.
   - Codex's hook keeps printing nothing at once, as today.
3. **Scope.** Claude Code 2.1.353 starts in auto mode, where its own classifier approves and no `PermissionRequest` fires. Layer 1
   therefore fires only in modes that ask: `default`, plan approval, and what auto mode escalates to the person. This changes how
   often the card appears, not its safety.
4. **Observed shapes**, which make "Allow always" (a) concrete:

   | `type` | Fields seen | Node |
   |---|---|---|
   | `addRules` | `rules[{toolName, ruleContent}]`, `behavior: "allow"`, `destination: "localSettings"` | accepted for the same tool only, written with `destination: "session"` |
   | `addDirectories` | `directories[]`, `destination: "session"` | refused: not offered |
   | `setMode` | `mode: "acceptEdits"`, `destination: "session"` | refused: not offered |

   `touch` and `mkdir` came with no `addRules`, so their card has no Allow always. The window shows none at all, not a disabled one.
5. **A terminal keypress wins.** It ends the hook, so a late answer cannot reach Claude Code in that case. The node's print-time
   check ("Races") stays as the second line of defence.

### Layer 1 built (t-12291)

On, from the step below. The maintainer, 2026-12-21 about 18:50, relayed by agent-224: "evet ne lazımsa yap". agent-249 read each step
before its push.

1. The node side, dormant (d87de0042):
   - `agora/request_permission`, the card and the one-answer lock;
   - agent-249's rulings D1 to D6. D1 replaces the 60 s first grace of "Autonomy": no hub link, or no trusted device, means no card
     at all.
   - the closes: a typed key (never a terminal's own reports), an `end` event, the hook going away, expiry.
2. `agora agent ask` (9a5f810c1, with 731d94773 for Windows' test).
3. The hooks writer and the end-to-end test (c6ad7e1f0):
   - the writer puts the ask entry on the manifest's `permission` event, with the binding minted for each launch;
   - a hub link that goes down closes the open cards;
   - `crates/agora/tests/hook_ask.rs` runs a real hub and node.
4. Claude Code's manifest asks (engine 49):
   - `PermissionRequest` is `ask = "permission"`, with no matcher;
   - `PostToolUse` and `Stop` are `ask = "end"`;
   - `ask_max_s = 600`, which is the node's expiry for every other card;
   - the hook's `timeout` is 610 s, so the node always answers first, and check 1 showed the dialog deciding after a hook's
     timeout anyway.

   Codex stays show-only (Amendment A, item 2).

   An agent the node took up from the holder after a restart holds no token on the node until its next launch, so its hook is
   refused (`disabled`) and the tool's own dialog decides, as for its reports (t-12359, agent-279's read on blackview).

The real-version smoke before the push (gmktec, Claude Code 2.1.353 on haiku in `default` mode, the rules of the checks above), on
this build:
- **The entry the node writes, against a stub node socket.** The hook sent `blocked` first, then one `agora/request_permission`
  carrying the binding, the run's token, the session id, `tool` `Bash` and `input` `{command, description}`.
  - Allow: the command ran.
  - Deny: it did not run, and the deny line reached the screen.
  - **A key in the dialog first:** the tool ran the command at once, but did not end the hook. Its connection stayed open until the
    tool exited, 41 s later. So it is the node that closes the card, not the hook going away. Under a node, the key reaches the agent
    through the node's terminal input, and the node closes the open card there and then as typed by the person
    (`typed_by_person`, the control tests). Here the key was typed straight into the tool's terminal, with no node, so only
    `PostToolUse`'s `end`, 0.5 s later, would have closed it. A Deny in the dialog runs no `PostToolUse`: that card closes by the
    key, or by `Stop` or the next prompt.
- **A person's own `PermissionRequest` hook beside ours** (agent-249's S2), answering at once the other way. The first answer
  counts, whichever it is:
  - their deny first, our allow 3 s later: the command did not run, and their message showed;
  - their allow first, our deny 3 s later: it ran.

  A hook of the person's that answers at once therefore always decides before a card can, and ours never overrides it. A hook of
  theirs that waits longer than the person takes to answer the card would be decided by the card's answer instead.
- **A scratch hub and node with the real Claude Code.** The node wrote the ask entry (timeout 610) into the run's hooks file. The
  hub's store holds the agent's states as reported, in order: idle, working, blocked, working, idle. That is `SessionStart`, the
  prompt, `PermissionRequest` through `agora agent ask`, `PostToolUse` and `Stop`. With no trusted device the node raised no card
  (D1), the dialog decided ("1" typed through the node), and the command ran.

Until ADR-0118 decision 19(b) is built (the maintainer's yes, 2026-12-21, t-12359), an agent that kept running through a restart
or update of Agora on its machine has its permission questions answered in its own terminal until it is started again: the window
can answer only an agent the running Agora started.

Owed after the push: the window focused again while a card is open, on Linux with a real Claude Code.

Checked after the push, on WHITE and the Mac:
- WHITE (agent-134, with the person's yes there): a real Claude Code 2.1.353 (`-p`, default permission mode, a scratch config dir)
  against a stand-in node on the pipe ran both entries as the writer words them: the Git Bash one and the native PowerShell file.
  Allow made the file and Deny did not, in both shells; each time a blocked report came 15–20 ms before the `request_permission`
  line, with the same session. `-p` shows no dialog, so a key in it was not tried there. `hooks` 7/0, `hooks_ask` 6/0, and the node
  builds.
- The Mac (agent-24): `agora --test hook_ask` 2/0 (run, not skipped), `hooks_ask` 6/0, the node's clippy 0.

The window with a trusted device on Linux, with the fake agent and the real `agora agent ask` (`scripts/e2e-permission-ask.mjs`,
t-12368; Chromium and WebKit):
- Allow and Deny on Home print exactly the allow and deny objects;
- a key typed in the agent's terminal first closes the card, and the hook prints nothing;
- a card stays open past a minute and across a reload, and Allow still answers it;
- Allow on the phone answers it.

A red run whose kinds do not ask shows no card.

## Amendment B: several questions, letting go from the card, and the key that lets go (t-17935)

Status: Proposed (agent-169 for agent-305, 2026-12-30). It goes beyond the fields the maintainer's schema OK of 2026-12-21 named, so it
waits for his word. Nothing of it is built before that word. agent-36 reads it.

What layer 2's build found, read on main 5a3db1047:
- A request of `AskUserQuestion` can hold several questions, each one or many, each with its own free answer. The named
  `ApprovalResolve` fields, one repeated `chosen` and one `other_text`, cannot say which index or text belongs to which question.
- While a `PreToolUse` hook waits, Claude Code shows no menu (the build notes' check 3, and the task's own check). So a person at the
  terminal sees nothing until the hook ends, and the card needs a way to end it without deciding. No named field or command does that:
  `ApprovalResolve` always carries a verdict.
- A window sends no `Hello`, so the hub does not know a window's capabilities (`crates/agora-hub/src/server/client.rs:88`). "An older
  window never sees the new kinds" therefore cannot be kept by the hub choosing which windows get them.

1. **The answer is per question.** In place of the flat `chosen` and `other_text` on `ApprovalResolve`: `repeated QuestionAnswer
   answers`, one per stored question in its order, each `QuestionAnswer {repeated uint32 chosen; string other_text}`. These are the
   ADR's two fields, nested. Every stored question has its answer, or the resolve is refused. In each, the indices rise, none comes
   twice, each is within the question's options, and there is a choice or a text; a question with `multi` false takes one index or a
   text, never both. The free answer is bounded (1 KiB each, 4 KiB in all, plain text with no control character but a line break).
   `agora-approval-v3` signs `sha256` of the canonical question set, then the number of answers, then per answer the number of its
   indices, each index, and `sha256(other_text)`, every part written as `F(x)` (its length, `:`, its bytes) as the always form does, so
   two different answers never give the same bytes.
   - **A request the node cannot answer back faithfully gets no card** (the hook prints nothing, the menu shows): the tool's `answers`
     are keyed by the question's text and multi answers go back as labels joined by ", " (build notes, check 2), so two questions with
     the same text, two options of a question with the same label, or a label holding ", " in a question with `multi` true, would
     read back otherwise than the person signed.

2. **"Answer in the terminal" on the card: `ApprovalRelease {approval_id}`.** A new command, unsigned.
   - **What it does.** It ends the open question with no decision (`elsewhere`): the hook prints nothing, the tool's own menu shows,
     and the card closes as answered in the terminal. That is what "no one can answer" already does at once.
   - **What it cannot do.** It approves, denies, chooses and writes nothing. It never reaches a request that is not a hook question of
     this node, it is refused for a card already answered, and the node writes nothing to the tool because of it. So it needs no
     signature: a hub that sent one could at worst move a question to the terminal, which the hub can already do by cutting the link
     (the cards close then).
   - **Who may send it.** A person's window that may answer that card: the hub routes it as it routes `ApprovalResolve`
     (`crates/agora-hub/src/dispatch.rs`: the unscoped owner; a viewer or a scoped member is refused), and the node takes it only from
     a client command, never from an agent's socket or the mesh.
   - Only for a hook question, permission included: for a permission card it closes the card and leaves the dialog, which already
     shows, to decide.
   - **Under the one-answer lock** (`HookAsks`): a release that comes after a signed answer was taken is refused
     (`approval.answered_elsewhere`); one that comes first ends the question, and a signed answer after it is `answered_elsewhere` and
     spends nothing. A test covers both orders.

3. **The key that lets go is swallowed, and it is said.**
   - While a question or plan card of an agent is open, that agent's pane says so in one line, in the window's words ("This question
     waits in Needs you"), with a button "Answer here", which sends `ApprovalRelease`.
   - The first key a person types in that terminal (`typed_by_person`) is not written to the agent: it lets go, as "Answer here"
     does, and the line then says to go on in the menu that shows. If it reached the agent, it might answer that menu a moment later
     (Enter picks the highlighted row, a digit an option).
   - **Typing stays swallowed after it** until the menu is there (the agent is seen blocked again) and the person has paused 500 ms,
     and never longer than 5 s, so a terminal is never left dead. A person who types "yes" and Enter, or a paste that comes in several
     writes, reaches the agent with nothing. The line says when typing goes through again.
   - **Ctrl+C and a lone Esc are not swallowed**, in either form a window sends them (the byte, or the keyboard protocol's sequence;
     an Esc that begins an arrow's or another key's sequence is not lone). They let go and reach the agent as typed: an interrupt is the
     person's, and it can pick nothing.
   - **Only input the node accepts lets go.** A key refused (no typing grant, a viewer) changes nothing. Text Agora itself types into
     the terminal (a wake, a prompt sent from the window) never lets go: it waits in the agent's queue, as it does while the agent is
     blocked, until the question ends.
   - With nobody touching anything the card ends at its expiry (600 s), and the menu shows then.
   - A permission card is unchanged: its dialog already shows, and a key there decides at once, as layer 1 built it.

4. **An older window.** It draws a question or plan card as a plain request (action and detail) with Allow and Deny, and signs v2. The
   node treats any v2 answer to a question or plan card as `ApprovalRelease`: the hook prints nothing and the menu shows. So an older
   window can move a question to the terminal but never answers one with what it did not show. Its result is `elsewhere`, never
   Allowed or Denied: the record and that window say "answered in the terminal".
   - A newer window offers the per-question answer and "Answer here" only where both the node and the hub state
     `needs_you.answer_v1`: a hub that does not know the new fields drops them when it passes the command on, and the v3 signature
     would then be refused. Elsewhere it draws the card as an older window does.

5. **An older node** does not state the capability: no question or plan card exists there, and its agents' menus show in their
   terminals as now. The manifest that asks for questions and plans needs `min_engine` 57, so an older engine refuses it rather than
   misreading it.
