# Agent accounts on nodes

> **Node-local step built (ADR-0134, 2026-11-30).** `agora node account add KIND LABEL | list | use KIND ID|default | status ID | login ID |
> remove ID`: opaque ids, a folder per account (`<data>/accounts/<id>/home`, owner-only) that the kind's `[accounts] config_dir_env` points
> the agent at, the choice per kind made on the node, the kind's credential names left out of a launch with an account, and
> `agent.account_unavailable` (`no_isolation`, `missing`, `confined`, `unreadable`) instead of any fallback, on every start, restart and
> resume. `status` runs the kind's `status` program for at most 15 s (no output kept); removal refuses while the account is chosen or an
> agent of its kind runs or waits to be resumed (or the node cannot be asked); `<data>/accounts/audit.log` records each action by id and
> kind. A removal renames the account's folder to `removing-<id>` beside its place, then writes the index, then deletes the files: a
> folder that cannot be renamed (on Windows also while a program has a file in it open) leaves everything as it was, and the node's start
> ends or undoes what a stop left. A folder no account names goes at a start only when `audit.log` says the account was removed; `agora
> doctor` names any other. That start deletes such files before it takes its agents up again, once per folder. Not yet: a confined agent
> with an account (refused), the choice per launch from a window (a schema step), and cached status.
> Shipped kinds with `config_dir_env` (t-6641): claude-code (`CLAUDE_CONFIG_DIR`) and codex (`CODEX_HOME`), each checked offline on a
> real release (an empty folder reads as not signed in, the default login untouched); a person's check with two real accounts each is
> still open. Their session and usage globs start at `{config_dir}` (engine 43), so a run in an account is read in that account's
> folder (also after a take-up), and a run whose account folder is not a real folder now is not read at all; a Codex run's shared
> skills go in its account folder's plugin cache. Claude Code's own status line command is still read from the ordinary
> configuration. antigravity, opencode and wrongstack name no variable yet.
>
> **Partly built (ADR-0084).** Built: one manifest field, `[accounts] credential_env`; the node's secret store (`agora node secret set|list|remove`, a
> file per name under `<data>/secrets`, owner-only, on every system; the macOS Keychain is not used); the policy line `credentials.<kind> = NAME, ...`;
> passing the listed secrets in the environment of agents of that kind only, and scrubbing every kind's declared names from the inherited
> environment otherwise; `agora doctor` naming, per kind, whether the node has a credential for it (names only; it does not know whether the login
> works). Still design, not built, everything below this note: login flows run by the node, `status` checks and `agent.not_authenticated`,
> accounts per agent (`config_dir_env`), a window entry for storing a secret (it would pass through the hub), and passing by file descriptor.
>
> **Design, not built (the rest).** Nothing below exists in the code yet: the manifest's `[accounts]` table is parsed but the node never runs a login, never raises `agent.not_authenticated`, and holds no per-account config directory or keychain entry. An agent that is not logged in shows its own login screen in the terminal. See [capabilities](../capabilities.md) and backlog P2-12.

Problem: an agent on a remote VPS needs its own login (subscription or API key). Credentials must stay on the
node (privacy, threat model T7).

Design:
- Each agent kind on each node has zero or more **accounts**, isolated by the agent's config directory
  (`[accounts].config_dir_env` in the manifest, e.g. a dedicated home per account).
- **Login flow:** the user clicks "Log in" in the window; the node runs the manifest's `login` command in a
  terminal streamed to that client (works for browser device-code and paste-code flows). For L2/L3 agents
  that expose authentication methods, the structured flow is used instead.
- **API keys** entered in the window are sent end-to-end to the node and written only to the node's
  OS keychain (Keychain, Credential Manager, Secret Service) or the agent's config; the hub stores only
  `{ kind, node, account_label, authenticated }`.
- **Status checks** run the manifest's `status` command periodically; failures raise `agent.not_authenticated`.
- **Multiple accounts** let users spread work across subscriptions; account choice is per agent start.
