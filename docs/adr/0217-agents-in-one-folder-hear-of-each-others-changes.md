# 0217. Agents in one folder hear of each other's file changes
Status: Proposed
Date: 2027-01-01
Task: t-19335

The maintainer's wish (2027-01-01): several agents work at once in one folder without worktrees. An agent that holds a file in its
context should learn that another has just changed it, and agents should get used to looking at the difference. Later the same evening: Agora
could also keep track, through the hooks, of the files each agent last read and changed. Nothing here is built.

Builds on [ADR-0052](0052-agents-run-in-selected-directories.md) (a shared folder's changes belong to the folder),
[ADR-0118](0118-a-terminal-agent-can-report-its-own-state-through-its-mesh-socket.md) (hooks report to the node),
[ADR-0173](0173-the-leader-is-told-when-a-shared-folder-holds-work-too-long.md) (the node looks at shared folders).

**Amends [ADR-0175](0175-every-agent-stays-on-the-mesh.md), decision 1, in one point.** That decision lets a hook add one *fixed* line to the
model's context, never another agent's text. Here file names stand in the line, and another agent chooses a file's name. Decision 5 says
which names may; the threat model gets a row for it.

**Three steps, each with its own yes.** Step one *tells* the agents, and lets them ask who was on a file. Step two would *refuse an edit once*; this
ADR advises against building it now. Step three *shows the person* each agent's last files; it needs a change of the protocol.

## Context

### What happens today

- Every tool call of Claude Code and Codex already runs our hook before and after it. The hook sends the tool's name and the call's id,
  never the path (`reportcmd.rs`, `call_said`).
- A lease is advice. It stops other leases and a write made through the node (`files.rs`), not an agent's own edit tool or shell.
- The node asks Git about each running agent's folder every 5 s, every 15 s when nothing moves (`watch_git`, `git_rest.rs`), and keeps
  only counts. The names of changed files are looked at every 5 minutes, for ADR-0173.

### What the tools do themselves

Tried on Claude Code 2.1.357 on Windows, 2027-01-01, one try each:

| After the agent read a file | What Claude Code did |
|---|---|
| Changed by the agent's own shell command, which named it | Said at once: one file you have read was modified, read it before editing |
| Changed since; then a **part** of it edited, and the part still fits | **Applied**, with a note that the file holds other changes |
| Changed since; then the **whole** file written | **Refused**: modified since read |
| Changed by a separate process, also while a command of the agent ran | **Nothing was said** until the agent touched the file |

Codex's own patch tool, tried the same day in a Codex session on macOS (ersins-macbook-air/agent-38), one try each: a patch over a line that
had changed since **failed** and wrote nothing; a patch whose lines were untouched was **applied with no word** of the other change, which stayed.

So both tools guard most of the writing. What is missing is the **telling**: the agent goes on thinking with the old text, and Codex says
nothing even when it writes beside another's change.

### How agents really read and write

One long session of aero/agent-5, which runs without permission questions: **8167 shell commands, 534 reads and 9 edits with the file
tools**; the median was 51 tool calls in an hour with any. Counted from the session's own record; one agent, so no average for all.

A rule that knows only the file tools would have missed nearly everything there. This is why decision 2 also takes paths named in a
command, and decision 3 rests on looking at the folder.

### What a hook costs

Agora 0.3.114, 2027-01-01, no build of ours beside it; 200 calls for each hook row, 40 looks for each folder row; median / p95 in ms. WHITE was
not empty: other programs kept about 40 % of its processors busy.

| | Linux (gmktec) | macOS (Mac) | Windows (WHITE) |
|---|---|---|---|
| The hook before a call | 2.7 / 3.6 | 6.3 / 7.3 | 118 / 197 |
| The hook after a call | 2.8 / 3.6 | 6.2 / 7.2 | 119 / 160 |
| The hook when no node answers | 2.5 / 3.3 | 6.2 / 7.1 | 93 / 134 |
| `git status` with new files, about 9,700 tracked | 17.5 / 20.7 | 24.4 / 25.9 | 74 / 122 |
| A walk by changed times (in Python) | 37 / 42 | 24 / 30 | 26 / 37 |

Nearly all of a hook's cost is starting processes, and **it is paid today already**. Step one starts none beside them. On Windows a walk is the
cheaper look at the folder, on Linux `git status` is; the build chooses by measuring.
Two cheaper ways were tried on Windows with Claude Code 2.1.358, one run each, for behaviour and not for time. Its **direct form** (a program with
its arguments, no shell) gets every argument unchanged; without the shell the report takes 70 ms here, not 118. A hook can also go **over the
run's own MCP line**, with no program start at all, and what it answers reaches the model before and after a tool call. That needs a short
timeout, because a server that hangs holds the agent, and it is its own decision: a Proposed amendment to ADR-0118. Step one works with either.

The same beside **one running cargo**, which is not the same as a full machine: on the Mac (10 cores) the load was only 2.8 to 3.8. 200 calls
and 40 looks; on Windows 60 and 40.

| | Linux (gmktec) | macOS (Mac) | Windows (WHITE) |
|---|---|---|---|
| The hook before a call | 3.4 / 4.3 | 6.7 / 7.5 | 266 / 942 |
| The hook after a call | 3.2 / 4.3 | 6.7 / 7.7 | 299 / 538 |
| The hook when no node answers | 3.1 / 4.0 | 6.9 / 7.6 | 203 / 906 |
| `git status` with new files | 21.0 / 25.3 | not measured | 118 / 375 |
| A walk by changed times (in Python) | 41 / 48 | not measured | 40 / 59 |

So only Windows is dear: beside a build, the two hooks of one tool call take about 0.57 s there (the two medians added), on the Mac about 13 ms
and on Linux about 7. Single calls on WHITE took up to 2.1 s; that machine is known to hold whole programs for a second or two, so this is not
laid on Agora.

## Decision, step one: tell

1. **Where.** A folder in which two or more agents run on one node. The key is the real path of the checkout: a worktree, or the same
   project on another machine, is another folder, and Git is where those meet. An agent alone in its folder costs nothing new.

2. **Which files an agent knows.** The node keeps for each session the paths it has met, with a fingerprint of each file at that moment, **when it
   last read it and when it last changed it**:
   - the path a file tool names (Claude Code `file_path`, `notebook_path`; every path of a Codex patch, both names of a move);
   - a path *named in a shell command*, when it is a file in the folder. A guess, and a harmless one: if wrong, one line too many.

   Read or changed is known from a file tool. From a command it is not: `sed -n` reads and `sed -i` writes. There the path counts as *named*, and
   as *changed* only when a look (decision 3) finds the file changed in that time and no other agent named it.

   From a command only simple file names count, quoted or not, taken against the tool's own folder. Anything with a variable, a pattern or code in
   it is passed over, nothing is ever run to find out, and a path whose place cannot be told for sure is left out (on Windows also short names,
   `C:name` and network paths). A cut or broken input gives no path at all.

   The hook's own process takes the paths out. **Only the tool's name and at most 32 paths go to the node, never content or a command,
   and none of it is logged.** A file met only by searching a folder (`grep -r`) is missed. A helper (subagent) counts as its session.
   All is forgotten when the session starts, is resumed or cleared, and when its context is compacted, as far as the tool says so.
   Memory only: 512 paths for a session, oldest out first. After a restart of the node nothing is known; the first look starts anew and
   tells nothing.

   **One file is one file, however it is spelled.** A Mac keeps "ş" or "ğ" in some names as two characters where Git says one, and there and on
   Windows `README.MD` and `Readme.md` are the same file (measured on macOS, agent-36). So every path, **Git's own names too**, is resolved by the
   system first, and only what comes out is compared; the checkout's own path is resolved the same way. For a deleted file its folder is resolved
   and the last name compared with the remembered one, without regard to capitals (where the disk has none) or to how an accent is stored. If that
   does not settle it, the line says "not known who".

   **A fingerprint** is the file's size, its time of change and, on Linux and macOS, the inode's change time, which moves even when a tool puts the
   other time back (`cp -p`, `tar`). A hash of its content is read again only when one of these moved. Above 1 MiB there is no hash, and the inode's
   time alone does not count there, since a mere `chmod` moves it. A file whose content lies only in the cloud is not read for a hash. The node
   never reads a file while a hook waits, and for a confined run only what its rules let it read.

3. **How a change is found.** One look at the folder, shared by all its agents, through the bounded Git runner that `watch_git` uses:
   after a call that could write, and at today's 5 s beat while anyone works. Looks are at least 2 s apart and at least ten times the last
   look's own length. None while nobody works. A moved HEAD adds the files between the two commits. Fingerprints are compared only for
   files that some session knows, so a file put back as it was says nothing. **No hook waits for a look:** it is answered from memory, and
   what the look finds later is told at the next call.

4. **Who did it.** For a change found between two looks:
   - **The agent's own.** Its edit tool named the path, or a command of its own that ran in that time named it: it hears nothing, and its
     fingerprint is renewed. Agents write mostly by shell, so without this each would hear of its own `sed` all day. The price: when its command
     only *read* the file while somebody without our hooks changed it, that change is missed.
   - **Another's.** An edit tool's hook that named the path names the writer. So does a command, as the fact it is: "a command of agent-14 that
     names it ran then". If two agents named it, both are said, also to each other.
   - **Nobody named it** (`cargo fmt`, `git checkout`, a person's editor): "not known who". If the agent's own command ran then too, the line says
     that, since the change may be its own. Never a guess.

5. **What is said, and when.** One fixed line in the model's context, at the agent's own next tool call or prompt, never in the middle:

   > Changed by others since you last saw them: "src/parser.rs" (aero/agent-14, t-42), "src/lexer.rs" (not known who). Call
   > folder_changes before you edit them or rely on them.

   At most five paths, then "and 12 more". Who knows none of the changed files hears nothing. The card's id stands there, never its title.
   - **Names.** A name is written as Git spells it, and only when it is plain: letters (with an accent stored apart) and digits of any script, space
     and `. _ - / + @ ( ) [ ]`, at most 200 bytes, in quotes. Any other, and any with control, direction or invisible characters, is counted, not
     written ("and 1 with an unusual name"); `folder_changes` shows it, as data. A plain name can still hold words; the sentence around it is fixed
     and says what it is.
   - **Limits.** A file is not named again until the agent looked at it or 10 minutes passed, and at most three times an hour. At most one
     such line in 2 minutes and 12 an hour for a session. What a limit holds back is not lost: the next line counts it. A file everybody
     writes, such as a list of follow-ups, would otherwise speak all day.
   - **With mail.** A hook's answer may hold both lines: the mail first (ADR-0175), then this one, together at most 1,500 bytes.

6. **After a command of 10 s or more**, which is mostly a build or a test: "While it ran, others changed 3 files here: …". It is told for any
   file of the folder, known or not, but not for what a system's file window leaves behind (`.DS_Store`, `._*`), so that a red is not taken for
   one's own. Files this run may not read are counted, never named. It comes
   from the looks made while the command ran; a change in the last seconds may come one call later. A failed
   command is the one that matters most. Claude Code ends it with another event (`PostToolUseFailure`), which carries no line of ours today;
   its documentation says that it may add context. **Not tried; to be tried before it is built.**

7. **Looking at the difference: `folder_changes`**, a read-only mesh tool.
   - Without a path: what changed here since this session last asked: paths, who when known, the card's id, lines added and removed. The
     first answer, and the first after a compaction, is everything not committed, as names and counts.
   - With one `path`: its difference to HEAD, at most 16 KiB. The answer says that it is the difference to HEAD and that **the caller's own
     uncommitted changes are in it too**. If HEAD moved since the last answer, it names the two commits, so a committed change is not
     missed. Agora keeps no copy of any earlier content.
   - **Who was on it: `folder_changes { path, who: true }`.** A mode, not a tool of its own. From memory, without a look at the disk: for each
     running agent of this folder that met the file, its id and when it last read, changed or only named it. Names and times, never content,
     under the same rules for confined runs and secret names as above. The answer always says since when the node has known anything, so that an
     empty one is not taken for "nobody".
   - The session's mark moves only when an answer was given (`who` moves nothing).

8. **Habit.** The line comes at the moment of the change and names the tool; that does the work. The mesh instructions only explain it.

9. **Agents without our hooks** (Antigravity, WrongStack, OpenCode and every ACP agent today) hear nothing by themselves. They have
   `folder_changes`, and a count of changed files in `workspace_status`. Nothing is typed into their terminals for this.

10. **Switch.** `workspace.change_notice = on | off` in the node's policy. Proposed default: on.

11. **Counting, to decide step two.** Without names or paths: lines said, and how often the agent looked or read the file within its next
    five calls. Kept on the node, shown by a command, sent nowhere.

### Must hold

- **Fails open.** No node, no answer, an old node: the tool call goes its normal way, as today. This step must add no waiting. A node that
  hangs costs a hook up to 2 s today (`BUDGET`); that is not made longer.
- **The hook never answers "allow".** In Claude Code that could take the place of the person's permission question. Step one prints
  context or nothing.
- **Confined agents (ADR-0047).** The node reads with its own rights, so `folder_changes` and the line name or show only what that run's
  own rules let it read, after links are resolved, inside its own checkout.
- **Secrets.** The names `is_secret_path` knows are never shown as a difference, tracked or not: only "changed". Ignored files are not
  looked at.
- **Git runs no program of the repository:** no external diff, text conversion, fsmonitor or optional lock. The runner has all four; the new
  difference goes through it.
- **Untrusted.** Paths and differences are another's text: names only as decision 5 allows, differences only inside `folder_changes`' answer,
  marked as data, cut and plain. A false report can cause a needless line or keep one back; it can stop nobody.
- **Codex asks for no new review of its hooks:** the commands stay the same, the new words travel in the run's environment as the tool's name
  does today.
- **Large inputs.** The hook reads at most 64 KiB of its input today, and a cut input gives no path. Writing a large file is such a case, so the
  limit goes up (4 MiB proposed, measured first). A longer input still gives none: no name is ever guessed from a piece.

## Decision, step two: refuse once (not proposed for building now)

Before an edit of a file that another changed since this session saw it, or is editing in this turn, the hook would refuse **once** with a
fixed sentence; the same edit sent again goes through, and the other agent is told. Nobody is ever locked out.

It would need: a light mark for each file on the node, set and checked in one step, that ends with the turn, the session, the run or a few
quiet minutes; no event and no new meaning for a lease (an old wide lease would be told, not enforced); and a change to ADR-0118, which
says that a hook of ours never blocks a tool. That would be a question of its own to the maintainer.

**Why not now.** Claude Code and Codex stop the dangerous case themselves, as far as tried. A refusal costs a turn each time, reaches no shell
write, and this rule of ADR-0118 protects people from us. Step one's counts will show whether anything is left for it to do.

## Decision, step three: the person sees it too (its own yes)

- **On an agent's page:** its last files, at most 20, each with *read*, *changed* or *named* and how long ago.
- **On an open file:** who was on it last, as in "agent-14 changed it 3 min ago; agent-5 read it 20 min ago".

The window has neither today, and the node sends neither. It needs **a new request and its answer under `schema/`** with a capability of its own; an
older node then shows nothing in that place. The window asks when a person opens the page, and nothing is pushed for every tool call, which
would be tens of messages in an hour for each agent. **The hub passes the answer on and keeps none of it**, yet file names do go through it then, as
they do today when a person looks at a folder's changes. Who may look at the folder's files may see this, nobody else. It comes after step one
has been in use, and the schema lines are written and shown to the maintainer first.

The names `is_secret_path` knows, and the files a confined run may not read, are left out here too, before the answer leaves the node. The hub
writes none of the names anywhere: not in its store, its log or its audit.

## What the list cannot know

- A file met only by searching (`grep -r`, a build, a test), or by a path put together with a variable or a pattern.
- Anything of an agent without our hooks: it is missing from the list, which is not the same as "did not touch it".
- Anything before a restart of the node, or before a session was resumed, cleared or compacted.
- Whether an agent still has the file in mind, or only once saw its name.
- Not tried: a network share, exFAT, a folder under iCloud, a Mac disk that does tell capitals apart.

## What this does not solve

- One build folder and one Git index: builds still wait for each other, and a commit can still take another's staged file.
- Half-written code: a test can run while another agent is between two edits. Decision 6 says so afterwards; it does not prevent it.
- Two files that break each other, each changed correctly.
- Two edits of the same file in the same second.

Who needs to be safe from these still takes a worktree.

## What changes where

Step one: node, the `agora agent report` command, two manifests, one mesh tool and its spec, the threat model. **Nothing under `schema/`, nothing
on the hub, nothing in the window.** An older node simply does not say the line. Step three alone adds a request under `schema/`, its way
through the hub and two places in the window.

## Alternatives

- **Refuse whenever another holds the file.** Two agents can lock each other out, and one that stops at its plan limit keeps the file.
- **A `git status` before and after every command.** It costs each call a look, 74 ms on Windows, and with four agents it still
  cannot say who.
- **A file watcher of the operating system.** Quicker to notice, but one more part for each system, with its own limits, and it cannot say who
  either. To be looked at again if 5 s proves too slow.
- **Keep the earlier content to show an exact difference.** A second copy of the sources in memory, secrets included.
- **Only teach the agents.** Leases show how that goes: it is forgotten.

## Build order

0. Try, before any code: a line added at `PostToolUseFailure`; the missing numbers above.
1. Paths from the hooks, what each session knows, the folder look. Tests: a name with its accent stored apart, changed by another agent, is told and
   named; `README.md` opened as `readme.md` is one file; another text of the same size with its time put back is told. Nothing is said yet; the
   counts show how often something would be.
2. `folder_changes`, with `who`.
3. The line of decisions 5 and 6, and the switch.
4. One week in the maintainer's own folder, then the counts go to the maintainer with a word on step two.
5. Step three, on its own yes and after its schema lines were seen.

Later, apart from this: a hook without a shell (`args`), and perhaps without a process of its own (an `mcp_tool` hook), would save most of
the cost on Windows. Both were tried once for behaviour (t-19338, "What a hook costs").

## Questions for the maintainer

1. Step one as above: may it be built?
2. On by default in a folder with two or more agents? Recommended: on. A switch that is off teaches nobody, and step one can stop nobody.
3. Step two waits for the counts of step one. Agreed? Recommended: yes.
4. Step three, each agent's last files in the window: wanted after step one? Recommended: yes; its protocol lines are shown to you before any code.
