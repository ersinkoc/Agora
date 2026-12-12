# 0172. Read a project's GitHub through the machine's own `gh` login

Status: Accepted 2026-12-10, with the schema of decision 7 (the maintainer's explicit answer to agent-224, 2026-12-10: "Evet")
Date: 2026-12-10

Proposed by agent-224 for board task t-6009, at the maintainer's request (2026-12-10: the board's GitHub tab shows nothing for any
repository). The maintainer approved writing it ("onaylıyorum"). Amends [ADR-0141](0141-project-github-tracking-and-approved-actions.md)
decisions 1 and 3 for reading only; [ADR-0143](0143-github-actions-need-a-signed-project-decision.md) and the write path are unchanged.

## Context

A project's GitHub tab is filled only by a node with a binding in its `github.toml` (ADR-0141). A binding needs a GitHub App created
and installed by hand, its private key in the node's data folder, three numeric ids and a node restart. No machine has one today, so
the tab is empty everywhere. It says only "No GitHub repository connected", without saying how to connect one.

Every machine that develops a project already has the GitHub CLI logged in (`gh auth status`) for its own work. The project's folder
already names its repository in its `origin` remote. These two facts are enough to read open pull requests, issues and checks.

## Decision

1. **A read-only binding of kind `gh`.** `github.toml` gains a second list, `[[gh_bindings]]` with `project_id` and `repository_id`.
   A gh binding reads with the machine's own `gh` login. It never writes: the node's GitHub client for a gh binding exposes GET
   requests only, so actions, drafts' Review action and receipts answer `github.binding_read_only`, and the window offers them only
   on an App binding. An App binding for the same project wins; both on one node is a configuration error, as two App bindings are.
2. **The token stays in memory, for one request at a time.** The node runs `gh auth token --hostname github.com` (the program found
   on the node's PATH at start, as the node's own user, with a 5 s timeout and a 4 KiB output cap) right before each poll. It holds
   the token only for that poll's requests and never writes it to disk, logs, protocol messages, agent environments or URLs. A
   missing `gh`, a logged-out `gh` or a refused token make the binding `unauthorized` in the tab, with the words to fix it
   (`gh auth login`). Polling keeps ADR-0141's rules: one in flight, 5 minutes, conditional requests, backoff, the visible limit.
3. **Finding the repository.** Connecting reads the `origin` remote of the project's folder on that machine. Only a github.com
   remote (https or ssh, `owner/name`) is taken. The node then asks GitHub for the repository's numeric id with the same token and
   stores that id. The binding follows the id from then on, so a changed remote (an agent can edit it) never moves the binding.
   Disconnecting removes the entry.
4. **Who connects.** Two ways, both ending in the node's own file:
   - on the machine: `agora github connect PROJECT` (and `agora github disconnect PROJECT`). It shows the repository, its
     visibility and who can read the titles (decision 6), and asks before writing;
   - from the window, the owner's **Connect with this machine's GitHub login** on the empty tab. It lists the project's machines
     whose node offers `github.gh_read.v1` and found a github.com remote. The person picks one, and the device signs a
     `ProjectGitHubConnect { project, node, repository full name }` decision. The node checks the signature (ADR-0020), that its
     policy allows it, that its own folder's remote names that repository, and that `gh` reads it. Then it writes the binding.
     The hub cannot connect a repository or choose a machine on its own.
5. **Policy.** `github.gh_read = off | owner` in the node's policy file, default `owner`: the machine's own CLI always works, and
   the window's signed connect is honoured. `off`, a mistyped value or an unreadable file refuse both and stop the gh bindings'
   polls at the next start. `agora doctor` shows the value and each gh binding.
6. **The empty tab explains itself.** With no binding, the tab shows the connect button above (when a machine offers it), or the
   two short ways to connect: `gh auth login` and then `agora github connect`, or the GitHub App steps. A connected tab names the
   way it reads ("through <machine>'s GitHub login, read only").
7. **Schema, append-only, with the maintainer's explicit OK.** `ProjectGitHubConnect` / `ProjectGitHubDisconnect` commands and their
   results; `ProjectGitHubResult.read_only`, plus the binding's machine; the capability `github.gh_read.v1`; error codes
   `github.binding_read_only`, `github.gh_missing`, `github.gh_logged_out`, `github.remote_not_github` and
   `github.repository_mismatch`.

## Security

| Threat | Handling |
| --- | --- |
| The `gh` token is broad (the person's whole account, often with write scopes) | It is read only for the moment of a poll, in memory, by the node's user, who can already run `gh`. The gh client sends GET only, to ADR-0141's fixed endpoints, with validated ids. Nothing writes through a gh binding. |
| An agent edits `origin` to point the binding at another repository | The binding is fixed by the numeric id at connect. A later remote change moves nothing. A window connect is refused when the node's remote does not name the signed repository. |
| An agent replaces `gh` on PATH to capture or forge output | The program is resolved once at node start, from the node's own PATH, as for other tools the node runs. An unconfined agent already acts with the owner's rights (ADR-0142), so this gains it nothing it did not have. Output is capped, and only a token-shaped line is used. |
| Private titles reach every reader of the project | Unchanged from ADR-0141, and stated by both connect paths before they write. |
| The person's own API quota is spent | One poll in 5 minutes per binding with conditional requests. A rate limit backs off and is shown. `github.gh_read = off` stops it. |
| The hub or another person connects a repository | Only the owner's signed decision, checked on the node under its policy, or the machine's own CLI. |

## Alternatives considered

- **Keep the GitHub App only and write a setup wizard.** The App still has to be created on GitHub by hand, so the tab would stay empty
  on most machines.
- **A fine-grained personal token pasted into the window.** A secret would cross the hub (against the invariant) or need its own
  node-local storage, and the person must make one by hand.
- **Cache the token on disk.** It saves one process start every 5 minutes, at the price of a copy of a broad secret. Rejected.

## Build order

1. Schema (decision 7) with fixtures; protocol.md; error codes with en/tr words.
2. Node: `gh_bindings` parsing, the gh credential source, the GET-only client, `agora github connect/disconnect`, policy, and
   doctor. Tests use a fake `gh` and a fake GitHub, never real tokens.
3. Hub and window: the connect decision, the empty tab's guidance, and the read-only label; screenshots in both themes.

## Build notes

- **Schema step (t-6009, agent-227).**
  - Messages: `ProjectGitHubConnectPlan` 217, `ProjectGitHubConnect` 218 and `ProjectGitHubDisconnect` 219, answered
    `ProjectGitHubConnectPlanResult` (CommandOk 104) and `ProjectGitHubConnected` (105). Also `ProjectGitHubResult.read_only` (11)
    and `github.gh_read.v1`, reserved on both sides until the node step.
  - Signing and codes: the signed bytes `project-github-connect-v1`, and the five codes. `github.remote_not_github` carries
    `reason` (`none` or `host`) and `host`.
  - How the tab finds the machines (decision 4): with no new event. The owner's window asks each machine of the project that offers
    the capability for an unsigned plan. That machine reads its own `origin` and `gh` login and asks GitHub for the repository. The
    tab lists the machines that answered, and the person sees the repository and its visibility before signing.
  - Not signed: the plan changes nothing and the disconnect only narrows, as `StartGrantEnd` and `RepoCloneCancel` do.
  - The binding's machine is the existing `ProjectGitHubResult.node_id`.
  - Decision 2's "unauthorized in the tab" is `GitHubPollState` `UNAUTHORIZED` (6), so the tab can say `gh auth login` rather than
    "unavailable".
- **Node step (t-6009, agent-227).**
  - "GET only" became "GET, or the fixed read-only GraphQL query" (agent-224's choice B): the poll reads open work with the same
    GraphQL query an App binding uses. `github/gh_read.rs`'s `GhRead` lets through only a GET of `/repositories/<id>` or
    `/repos/<owner>/<name>`, and a POST to `/graphql` whose body is exactly the module's constant query and its variables. Any
    other request is refused before it leaves the machine, and tests change every byte of the query to prove it. The query is
    a single `query` operation, no `mutation` or `subscription`.
  - The token: read with `gh auth token --hostname github.com` for one poll and dropped after it. It is in no error (the client's
    errors carry no text), no log line, and no redirect (the client follows none).
  - `GitHubStateReported.read_only` (10) carries the label to the hub, which copies it to `ProjectGitHubResult.read_only`.
  - The machine's own CLI is `agora node github connect` / `disconnect`, run in the project's folder, over the node's local socket.
  - `agora doctor` says `github.gh_read = off`, and each gh binding with a warning when it cannot read (policy off, or no `gh`
    found at start).
  - Review (agent-224): the unsigned plan runs `gh` and spends the person's GitHub quota, so one node plans one repository at most
    once per 10 s (`rate_limited`, before `gh` starts). The bound follows the repository, not the project id, since every spelling of
    a project reads the same folder; the machine's own CLI is held to it too. An unreadable policy file refuses the plan and the
    connect alike (decision 5), and the signed connect's checks have one test per refusal.
- **Window step (t-6009, agent-227).**
  - The empty tab of the owner's window (role owner) asks each machine the project's folders are on that is online and offers
    `github.gh_read.v1` for a plan, once when the tab opens. A machine whose folder has no `origin` at all is left out; any other
    refusal is shown in that machine's row in its error words. A plan asked again within the node's 10 s is "asked a few seconds ago",
    with **Ask again**.
  - **Connect with <machine>'s GitHub login** signs `project-github-connect-v1` for that machine, project and repository (the plan's
    `owner/name`, unchanged), valid two minutes, and sends `ProjectGitHubConnect` to that machine. The tab reads again after it is
    answered; a refusal stays in the row.
  - The empty tab names both ways to connect (`gh auth login` and `agora node github connect`, or a GitHub App). A tab whose binding is
    read only says "Read through <machine>'s GitHub login, read only", and `UNAUTHORIZED` says that machine's login does not work, with
    `gh auth login`.
- **Disconnect in the window (t-6435, gmktec-ubuntu/agent-42, 2026-12-12).** The owner's read-only tab offers **Disconnect**. Before,
  removing a binding was only the machine's own CLI. It asks first: "Stop reading <repository> with <machine>'s GitHub login?", with
  **Keep it** as the first, focused answer. Then it sends `ProjectGitHubDisconnect` to the binding's machine (`node_id`), unsigned as
  decision 3 allows, and reads the tab again. A refusal says "Could not disconnect". An App binding, a member's window and a viewer's
  window get no Disconnect; the hub also refuses it to any but the unscoped owner.
  - Disconnect stays on the machine (`agora node github disconnect`); the window offers no Disconnect yet (follow-ups).
  - Screenshots: `docs/ux/screens/github-connect-*.png` and `github-read-only-*.png`, from the demo page `#/gallery/github`
    (`scripts/screenshots-github-connect.mjs`).
