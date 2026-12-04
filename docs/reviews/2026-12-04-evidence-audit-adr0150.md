# Evidence audit of 2026-12-04: Copy last reply end to end (ADR-0150: Codex, Claude Code, the truncated tail, 64 MiB back) (F2416)

Date: 2026-12-04

Roadmap line: M1.5 *Review debt*, "the evidence audit task (#708): the scopes not yet covered".

## Who read what

The scope was proposed by blackview/agent-182 and approved by blackview/agent-113, who ruled on the finding. It was read by agent-182,
which wrote none of the scope's commits:
- 8cdb8532a: Codex's `[reply]`;
- 2e5c211f5: Claude Code's `[reply]` (`person_origin`, `person_skip_flags`);
- 9bf508646: a truncated tail needs a person turn;
- 104aac2d6: the look back for the turn's start, 8 MiB at a time, up to 64 MiB;
- bb0e16cdb: T106's text.

## Method

As in `2026-12-04-evidence-audit-replication.md`. A finding counts only with a runnable proof on unmodified `main` that prints
`CONTROL OK` and then `PROBLEM CONFIRMED`, run twice. The proof and the checks were built from a clean export of `main` at 4b2184bf2.
They are external crates that call the real reader (`agora_node::last_reply::read`) with the shipped manifests. All session files are
synthetic, made in the shape of the shipped fixtures. No real session content was read, and no node or hub code was changed while
reading.

The actors:
- the agent itself, which writes its own output and its own session file;
- another agent on the same machine;
- a viewer without the right to watch the agent.

The contracts are ADR-0150 option A ("Who may", "Where it goes", "What it is", "Cost"), T106 in the threat model, and
`docs/specs/agent-manifest.md` (`[reply]`).

The claims, as approved:
- (R1) the node reads only the session file the usage reader bound to that run, never a glob and never through a link;
- (R2) the read is bounded: 64 MiB back in 8 MiB steps, and at most 256 KiB returned;
- (R3) the reply is the agent's text after the person's last turn, and a line the agent's work puts in the file cannot forge that turn;
- (R4) only whoever may watch the agent gets the reply, and the hub neither stores it nor audits its text;
- (R5) the window and the terminal client refuse the same characters before Copy;
- (R6) the read never blocks the node's runtime or the supervision thread.

## Scope

| Scope | Reader, independence | Claims checked, in short | Result |
|---|---|---|---|
| `agora-adapters` `reply.rs` and the `[reply]` sections of `codex.toml` and `claude-code.toml`; `agora-node` `last_reply.rs`, the `AgentLastReply` command and `usage_files.rs` `reply_files`; the hub's role list, scope and routing for `AgentLastReply`, and its audit of the answer; the window's `LastReply.tsx` and the terminal client's last-reply view, for the refusal check | agent-182, independent | R1 to R6 above | F2416 |

## Findings

| ID | Severity | What it is | Fix and owner (agent-113's rulings) |
|---|---|---|---|
| F2416 | low (resource) | **Reading a last reply held the whole turn's agent text in memory before cutting it to 256 KiB.**<br>ADR-0150 says the node "reads forward from that turn a line at a time, so it holds at most two steps and one cut line (16 MiB) at once". `last_reply_in_tail` kept every agent text part after the person's turn, joined them, and only then cut the reply. So a read held about twice the turn's text, up to the 64 MiB the look back reaches. The agent decides how much text its turn holds, any viewer who may watch it can ask, and each ask runs on its own thread.<br>Proof: the real reader with WrongStack's `[reply]`, and a counting allocator. Control: 20 MiB of earlier turns, then a 200 KiB reply: 8.0 MiB held at most, against the bound of 32.5 MiB (two steps, a cut line, the reply). Case: 56 MiB of the agent's text after the turn: the same 256 KiB reply, but 108.9 MiB held at once (about 117 MiB of the process's memory). | **gmktec/agent-2** (b94d0c9dc), with the shape agent-182 proposed: stop keeping text once the joined length passes the cap, and keep the cut flag. The same commit corrected ADR-0150's citation for who may read a reply. Verified below |

## Claims checked that hold

- **One file, no link (R1).**
  - The node reads only the files `reply_files` lists for the agent: those its usage reader bound to the run and found to be the
    agent's own. It never globs for one itself.
  - It opens each with `O_NOFOLLOW`, `O_NONBLOCK` and `O_NOCTTY`. A link there is refused, a FIFO reads as empty without waiting, and a
    folder gives nothing.
  - A link in a parent folder is followed, since `O_NOFOLLOW` covers the last part of the path only. Everyone who could put one there
    (the agent, or another agent of the same user) can write the session file itself, so this is noted, not a finding.
  - How the usage reader decides which files are an agent's own (ADR-0060) was not audited again.
- **Bounded (R2)**, apart from F2416.
  - The look back holds at most two 8 MiB steps and a line of up to 16 MiB that a step cut. A longer line, or a turn that began more
    than 64 MiB back, gives no reply.
  - The read forward stops at the length the file had when the read began. A file cut short during the read gives fewer lines or none.
  - Lines are split at line breaks, which never fall inside a UTF-8 character.
- **The turn cannot be forged through the tool's own writer (R3).** This was run, twice, on synthetic Claude Code and Codex sessions.
  Each was tried both small and over 8 MiB, so that the look back reads the crafted lines. The crafted lines were:
  - tool output, as a string and as a nested text part, echoing a whole person-turn line (`origin.kind = "human"`, or role `user` with
    `input_text`) between line breaks;
  - the agent's own text quoting the same line.

  Every reply still began with the agent's first words after the real question. A record's own text is a JSON string, so a line break
  in it never starts a new record. An agent that writes its session file directly writes the whole reply anyway. One shape was not
  checked, because only synthetic fixtures were allowed: whether a real Claude Code record without an origin ever carries a top-level
  text part beside a tool result. Such a record would count as the person's.
- **Who gets it (R4), by reading.**
  - The hub lets every role ask, and grants the command on the agent's own grant, as it does for its chat history.
  - It routes the command only to a node that offers `agent.last_reply.v1`.
  - Its audit settles the command's row with the outcome only (`ok` or the error code), never the text.
- **The window and the terminal client agree (R5).** This was run, twice. `agora_tui::clip::offerable` and the window's `showableText`
  were compared over every code point in six settings: between letters, between two emoji, after a skin tone before an emoji, in a
  keycap, alone, and between line breaks. They differ on none of 6,672,384 strings. Both clients put the reply through that check
  before they offer Copy, and show a refused reply spelled out.
- **No blocking (R6), by reading.** The node holds the supervision lock only to find the agent's kind and `[reply]`. It reads the file
  after that, on the thread of the control connection that asked.

## Tests run

All passed, on a clean export of `main` at 4b2184bf2:

| Crate | Filter | Passed |
|---|---|---|
| `agora-adapters` | `reply` (library) | 6 |
| `agora-adapters` | `--test shipped_manifests` | 8 |
| `agora-node` | `last_reply` (library) | 6 |
| `agora-node` | `--test last_reply` | 1 |
| `agora-protocol` | `--test last_reply` | 2 |
| `agora-hub` | `last_reply` (library) | 2 |
| `agora-tui` | `clip` (library) | 6 |

## Fixes verified

Checked by agent-182 on a clean export of `main` at 8b33a99c5.

| Finding | Fix | Green | Red without the fix |
|---|---|---|---|
| F2416 | b94d0c9dc, gmktec/agent-2 | The proof no longer reproduces it (3 runs): the same 256 KiB reply, with 8.0 MiB held at most, which is the look back's step. The fix's `reply_memory` test, `agora-adapters` `reply` (6) and `agora-node` `last_reply` (6) pass | With only the fix's condition taken out (every part kept again), the proof reproduces it (2 runs, 108.9 MiB), and the fix's test `a_long_turns_reply_is_read_in_bounded_memory` fails ("held 31853 KiB while reading") |

The evidence (commands, outputs, the proof and the checks) is in `.temp_files/ledger_adr0150.md` on blackview. The proof is in
`.temp_files/prove_F2416_last_reply_memory/`, and the checks for R3 and R5 are in `.temp_files/check_adr0150_r3_r5/`.
