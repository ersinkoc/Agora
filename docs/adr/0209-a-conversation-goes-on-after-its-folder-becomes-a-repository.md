# 0209. A conversation started in a plain folder goes on after the folder becomes a repository
Status: Accepted 2026-12-24 (the maintainer, in agent-305's window: "Evet, sürsün")
Date: 2026-12-23

Proposed by agent-304 for card t-13830 (found while measuring t-13820; agent-305 asked for it). Nothing of it is built before the
maintainer's yes.

## Context

A person starts an agent in an empty folder. While it works, the folder becomes a repository: `git init`, a first commit, `git remote add
origin`. After a reboot the agent is offered for resume, and the resume is refused for good (`agent.folder_changed`: "The folder is gone
or belongs to another project"), although it is the same folder. Measured with a real node on 2026-12-23:

| the folder at the reboot | its project id | resume |
| --- | --- | --- |
| no repository | `folder:…` | comes back |
| `git init`, no commit | `folder:…` | comes back |
| first commit | `#root` | refused |
| remote added | `host/path#root` | refused |

The check compares the project the ledger recorded at the start with the one worked out from the folder now (ADR-0052). It protects two
things: a conversation must not go on in another project's files, and an agent must not get another project's board, mail, leases and
grants by writing a `HEAD`, a remote or an `.agent-project.json` (T8b, T15).

## Decision

1. **The resumed agent stays in the project its record names.** As at a node's start (t-13820), what the folder says now never moves it. So
   nothing the agent wrote can bring it into another project, and no new question is needed for the cases in 2.
2. **Two changes are no longer "another project"**, when the folder is at the same canonical path:
   - the record names this very folder (`folder:…`, whose identity is its path on this machine) and the folder is now a repository;
   - the record names a repository without a remote (`#root`) and the folder now has the same root commit with a remote.
3. **Every other change is refused as today**: another root commit, another remote, another `.agent-project.json`, a folder that is gone,
   moved or reached through a link. A change from one project to another keeps `agent.folder_changed`; the person starts a new agent there.
4. **Only what the node reads at the resume counts.** When the folder cannot be read then (Git finds no room, a half-written identity file),
   the answer is "not known": the resume is refused with an answer that can be tried again, and is never taken for one of the two changes
   in 2 (t-13471).
5. **Confinement follows the folder, not the name.** A confined agent's folders and Git access are worked out for the repository that is
   there now (T8), though the agent is shown under its old project. A `.git` that is a link or names a place elsewhere is refused as today.
6. **One rule for every resume.** A person's resume, the automatic one after a reboot and one for waiting mail go through the same check
   (`control/execute.rs`, `resume_agent_who`). These stay as they are: a new start, "Start again" and a fork use the folder's project of
   now and refuse another one; a task's move and its checkpoint compare the recorded project with the task's, never with the folder.
7. **A new start is unchanged.** It uses the folder's project of now, and asks before accepting a changed one (`accept_identity_change`).

There is no schema change.

## Consequences

- The person gets the conversation back. It is shown under the folder's old project, as it was before the reboot; a new agent in the
  same folder is shown under the repository. The two are in two projects until the old one is started afresh.
- A folder that was deleted and replaced by another repository at the same path is resumed too when the record names the folder. Today
  the same happens when it is replaced by another plain folder: a plain folder's identity is its path, nothing more.
- Tests: the four states above with a resume after a reboot; another root commit, another remote and another identity file still refused;
  an agent that writes itself another project's identity stays in its own project; a folder that cannot be read is "not known"; a confined
  agent gets the access of the repository there now; a `.git` that is a link or leads elsewhere is refused; an automatic resume and one
  for mail follow the same rule.
- Docs: `docs/security/threat-model.md` (T8b, T15), `docs/specs/protocol.md` (`agent.folder_changed`).

## Alternatives

- **Ask the person, with both names, and move the agent to the new project** (as a launch does). It puts old and new agents under one
  project. It needs a field in `AgentResume`, a signature over it, and an answer for what moves along (board tasks, mail, leases,
  grants). It could follow later for a real change from project A to project B; this decision does not stand in its way.
- **Move the agent without a question when its folder had no project.** Refused: the agent can make the repository itself, with another
  project's root commit, and would be in that project after the next reboot.
- **Leave it.** The person can start a new agent in the folder, but not with the conversation they had.
