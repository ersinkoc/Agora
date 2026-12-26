# 0213. Claude Code may read and send agent messages without asking, when the machine's person says so

Status: Accepted 2026-12-26 (the maintainer, in agent-305's window: "mesaj izni evet", message permission, yes). They were told before that
a rule also skips Claude Code's own check in auto mode, that the choice is off by default, and that the warning is shown when it is made.
Date: 2026-12-26

## Context

Agora gives each agent message tools (the `agora-mesh` server). Claude Code asks the person before it uses a tool of such a server, tool by
tool and folder by folder. An agent that nobody watches then stands still at "may I read the inbox?", and the agents that wrote to it wait.

Claude Code takes rules of its own: `permissions.allow` with exact tool names (`mcp__agora-mesh__inbox`). The rules of all its settings
files are added together; a "deny" goes before an "ask", an "ask" before an "allow". Agora already gives each run a settings file of its own
(`--settings`, the hooks of ADR-0118), which only that run reads.

**Tried on 2026-12-26** with Claude Code 2.1.357 on Linux, in a scratch home, with a made-up key, a fake model server and a fake tool server:

- A rule in the `--settings` file does not get around the question about the folder ("Trust this folder?"). It holds from the person's yes on.
- It is exact: the tool it names runs without asking; the other tool of the same server still asks.
- An "ask" for the same tool in the project's own settings wins, and Claude Code names that rule in its question.
- A change of the file does not reach a session that runs, in either direction.
- This version starts in "auto mode", where Claude Code checks a call itself instead of asking the person. **A tool named by a rule runs
  without that check too.** How the check judges one of our messages was not seen: a fake server cannot answer it.

Not tried: macOS, Windows, a company's managed settings (the docs say a company can allow only its own rules; ours then do nothing).

## Decision

1. **Off by default, and the person's choice for one machine.** Nothing changes on a machine where nobody chose it.
2. **Reading and sending messages, and nothing else.** The exact names, never a pattern:
   `inbox`, `inbox_wait`, `agents_list`, `workspace_status`, `machines_list`, `task_list`, `team_status`, `project_notices` (reading), and
   `send_message`, `ask` (sending). `ask` also waits for the answer. Reading covers what these tools show today: `agents_list` and
   `machines_list` with the scope "hub" also name other projects, their agents and machines.
   Never starting an agent, an agent's screen, approvals, handing over, cards or locks (leases). A tool added later is not in the list until a change of this record puts it there.
3. **Only in the run's own settings file.** Nothing is written into the person's or the project's settings. Without the choice the file
   holds no rule, so taking it back leaves nothing behind.
4. **Made at the machine, never by the hub.** The first step is a line in the machine's policy and a command that writes it. Neither the
   hub nor a window can set it. The command refuses when an agent starts it: by the environment Agora gives an agent, and by the process
   tree ("the agent's own process or one below it", ADR-0158). What this does not stop is under "The risk".
   A switch in the window is a later step, with its own signature and schema change.
5. The line is `mesh.unasked_tools = off | messages`, default `off`. A value the node does not understand is `off`, and `agora doctor`
   says so, as for the other lines.
6. The command is `agora node message-tools ask | allow | status`. `allow` says the risk in the words below and asks for a yes in a
   terminal of its own; there is no `--yes`, and without a terminal it changes nothing. All its words are in `locales/` (English and
   Turkish). All three say that agents already running keep what they were started with, and how many those are.
7. The list of tools is in the node. The agent's manifest says only how its rules are written and where they go, so a manifest a person
   puts in place cannot make the list longer, and an agent without such a form is not touched.
8. **The person sees the choice.** `agora status` and `agora doctor` say when it is on. One line in the audit log says when it changed, also
   when the file was changed by hand; a start with the rules is written there too (`unasked_tools`, with the agent's name), without any
   message text.
9. **No file for the rules alone.** They go into the settings file a run gets anyway, on every system. A run that gets none (reports are
   off, `agents.self_report = off`, or a confined run whose file the system cannot grant) gets no rules; the command says so when the
   machine's policy makes it so. (Corrected on 2026-12-26: this point said that Windows without Git Bash has no such file. It has one.)

## The risk

An agent reads text that others wrote: web pages, files, messages. A text can mislead it. Today a person, or Claude Code's own check,
sees each message before it goes. With this choice **an agent that was misled can write to every agent of its project, on other machines
too, and nobody is asked first.** What still stands: the agents that receive it take it as information, not as an order; each message names
its sender; the limits on how many messages an agent sends stay; approvals and starts are still asked and signed on their machine.

**A process of the person's own user can write the policy file**, as it can with every other line of it. An agent without confinement runs
as that user, so an agent could switch this on for the ones started after it. The command's refusal does not stop that; the line in the
audit log, `agora status` and `agora doctor` make it seen.

The command says it in these words: "Claude Code agents on this machine will read and send messages between your agents without asking you,
and without Claude Code's own check. If a text misleads an agent, it can write to your other agents, also on other machines. Starting an
agent still asks, and so does everything else that needs your permission."

## Considered

- *Reading only.* Safer, but the agent then stops at its first answer. The maintainer chose both.
- *A pattern for the whole server.* A new tool would slip in unseen.
- *The person's `~/.claude/settings.json`.* It would hold for sessions outside Agora too, and stay after Agora is gone.
- *Cards and locks as well.* They are asked as often in daily work. That is a question of its own to the maintainer.

## Consequences

- A person who has set "ask" or "deny" for these tools keeps it: Claude Code puts those first.
- The choice reaches an agent at its next start, in either direction.
- Tests use the fake agent: with the line off no rule is in the file; with it on exactly the ten names; an unknown value is off;
  an agent that runs the command is refused, and nothing changes without a terminal.
