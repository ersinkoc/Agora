# Quota deduplication: which account identity each tool leaves on a machine (node-side facts)

gmktec-ubuntu/agent-42, 2026-12-17, for t-10166 (agent-224's ask; agent-249 writes the design). The question: Usage shows the same
Claude Code, Codex or Antigravity login once per machine, so the same plan windows appear several times. Is there a stable, non-secret
account identity on the machine that two machines signed in to the same account would share?

This page holds facts only, read on one machine. Whether and how to use them is [ADR-0165](../adr/0165-match-subscription-accounts-across-machines.md)'s
question (Proposed, deferred 2026-12-13 until "a provider exposes a supported, stable account id tied to the run").

## Method

- **Machine and tools.** gmktec-ubuntu (Linux), with each tool signed in by the maintainer: Claude Code 2.1.351, codex-cli 0.177.4,
  and agy 1.5.30 (snap `antigravity-cli`).
- **Read-only.** No login, logout, refresh or network call was made beyond the tools' own read-only commands: `claude auth status --json`,
  `codex login status` and `agy usage --json`, which the node already runs.
- **No values.** A script printed each file's key paths with a type, a length and a format class (uuid, email-like, jwt, prefixed id,
  timestamp). It never printed a value, and for a JWT only its payload's claim names and their shapes. Where two fields might be the
  same, it printed only whether they are equal.
  - One slip, kept here so the check is repeatable safely: its first version printed object keys verbatim. In `~/.claude.json`'s
    `knownAccounts` the keys are account UUIDs, so those reached the local terminal. Nothing left the machine and none is on this page.
    The script now masks any key shaped like data.
- **Not checked.** A second machine: whether two machines show the same value was not compared. That needs the same pass on another
  machine plus a comparison that does not reveal the value (see "To settle" below). A live Claude Code status line was not captured
  either: that needs a real-agent run.

## Claude Code

| Where | Field (key path) | Shape | What it identifies |
| --- | --- | --- | --- |
| `claude auth status --json` (supported CLI output, ADR-0149's probe) | `orgId`, `storedLoginOrganizationUuid` | uuid | the organization |
| same | `email` | email-like | the login (personal data) |
| same | `subscriptionType`, `planTier`, `authMethod`, `loggedIn` | words, bool | the plan, not an identity |
| `~/.claude.json` (the tool's own state file, undocumented) | `oauthAccount.accountUuid` | uuid | **the account** |
| same | `oauthAccount.organizationUuid`, `.emailAddress`, `.organizationRateLimitTier`, `.userRateLimitTier` | uuid, email-like, words | organization, login, tiers |
| same | `userID`, `machineID` | 64 hex each | this install / this machine, not the account |
| same | `knownAccounts` | object keyed by account uuid, each with `emailAddress` and `organizations` | every account ever signed in here (3 on gmktec) |
| `~/.claude/.credentials.json` (credential file) | `claudeAiOauth.accountUuid`, `.organizationUuid` beside `accessToken`, `refreshToken` | uuid | the account and organization |

What the values have in common (equality only):

- the status command's `orgId` = `storedLoginOrganizationUuid` = `oauthAccount.organizationUuid` = the credential file's `organizationUuid`;
- the credential file's `accountUuid` = `oauthAccount.accountUuid`;
- `accountUuid` ≠ `organizationUuid`.

**The supported command gives no account id:** it gives the organization's id and the email. The account's UUID is only in the
state file and the credential file. An organization can hold several people (a Team plan), so matching by `orgId` alone would merge
different people's limits there. `email` names one login but is personal and guessable.

## Codex

| Where | Field (key path) | Shape | What it identifies |
| --- | --- | --- | --- |
| `codex login status` (supported CLI output) | text "Logged in using ChatGPT" | text | no identity at all |
| `~/.codex/auth.json` (credential file) | `tokens.account_id` | uuid | the ChatGPT account (workspace) |
| same, `id_token` and `access_token` JWT payloads, claim `https://api.openai.com/auth` | `chatgpt_account_id` | uuid | the same account (equal to `tokens.account_id` in both tokens) |
| same claim | `chatgpt_user_id`, `user_id` | `user-…` | the person |
| same claim (access token) | `chatgpt_account_user_id` | `user-…__<account>` | the person within that account: equal to `user_id + "__" + chatgpt_account_id` |
| same claim (id token) | `organizations[]` (`id` `org-…`, `title`, `role`, `is_default`) | 1 entry here | the API organization |
| same claim | `chatgpt_plan_type` | word | the plan, not an identity |
| JWT `sub`, `email` | | text, email-like | the person / login (`sub` equal in both tokens) |
| `~/.codex/sessions/…/rollout-*.jsonl`, the `session_meta` line (a file the node already reads for plan limits) | `payload.creator_account_id` | uuid | **the account that started this session** |
| same line | `payload.account_scoped` | bool or absent | not interpreted |

- **Run-bound account in a non-credential file.** `creator_account_id` is on 135 of the last 161 rollouts on gmktec (codex-cli 0.160.0 through
  0.177.4), and on all 135 it equals the current `tokens.account_id`. The 26 without it were not looked into.
- **Nothing on the plan-limits line.** The `token_count` line carries `rate_limits` with `limit_id`, `primary` / `secondary`,
  `credits`, `plan_type` and others, but no account field.
- **Account versus person.** `chatgpt_account_id` (and so `creator_account_id`) is the ChatGPT account, which in a Team or Business
  workspace is shared by its members. The person within it is `chatgpt_account_user_id` or `chatgpt_user_id`, which exist only in the
  credential file. Whether Codex limits are per person or per workspace on such plans was not checked here. On a personal plan the
  two name the same person.

## Antigravity (agy)

| Where | Field (key path) | Shape | What it identifies |
| --- | --- | --- | --- |
| `agy usage --json` (supported CLI output, ADR-0091 Amendment A's source) | `command.data.groups[].buckets[]`: `id`, `name`, `description`, `window`, `remaining_fraction`, `reset_time`; also `response`, `usage`, `conversation_id` | text, numbers | no identity: no string in it has an `@`, a UUID or a long number |
| `~/snap/antigravity-cli/common/.gemini/antigravity-cli/antigravity-oauth-token` (credential file) | `id_token_email` beside `token.access_token`, `token.refresh_token` | email-like | the Google login (personal data) |
| same | `auth_method` | word | not an identity |
| `jetski_state.pbtxt` in the same folder | `installation_uuid` | uuid | this install, not the account |
| `~/snap/antigravity-cli/common/.config/antigravity/credential-user-scope` | one token | 17 alphanumeric | not interpreted |

- **The only account identity is the email,** in the credential file. The access token is opaque (not a JWT), and no Google `sub` or
  account id is stored.
- **Folder location.** Under the snap the folder is the snap's own home (`~/snap/antigravity-cli/common/.gemini/antigravity-cli/`), not
  `~/.gemini/antigravity-cli/` as the manifest's comment says. `~/.gemini/` here holds Gemini CLI's files.

## How the node knows the account today

- **Named accounts ([ADR-0134](../adr/0134-agent-accounts-are-configured-on-the-node.md)).** `agora node account` makes each one with a
  random node-local id (`acct-` plus 16 hex), a kind, an owner-chosen label and a folder of its own.
  - Nothing of it reaches the hub (`crates/agora-node/src/accounts.rs`).
  - The same provider account set up on two machines gets two unrelated ids. Only the labels, which the owner chose, can agree.
- **Default login ([ADR-0149](../adr/0149-show-the-default-subscription-account-on-its-machine.md)).** Only Claude Code declares a
  probe (`[accounts] default_login = "claude_auth_status"`).
  - The node keeps `loggedIn`, `authMethod` and a bounded email for a `claude.ai` login, and discards the rest, `orgId` included
    (`claude_default_login`).
  - The email is relayed only to the owner's own device and never stored by the hub.
- **Plan-limit readings ([ADR-0091](../adr/0091-plan-limits-of-subscription-agents-are-shown-from-the-tools-own-output.md),
  ADR-0156, `crates/agora-node/src/quota_routes.rs`).** A reading is attributed when it is observed:
  - to the account the machine launched the run with (a status-line report on that run's socket);
  - to the default login, when a file reading can be shown to belong to it;
  - otherwise to no account ("coupling unknown").
  - Across machines, only the owner-named groups (ADR-0156) join readings today.
  - The reader takes only the window, the percentage and the reset time from a line. A test holds that no account field is taken
    (`nothing_but_the_allow_listed_numbers_is_taken_from_a_line`).

## Would two machines with the same account yield the same identity?

| Tool | Candidate | Same on two machines? | Run-bound? | Source kind |
| --- | --- | --- | --- | --- |
| Claude Code | `oauthAccount.accountUuid` | expected yes: one account record, distinct from the per-install `userID` and `machineID`. Not compared across machines here | no (the machine's current login; a named account has its own folder and so its own file) | undocumented state file, or the credential file |
| Claude Code | `orgId` | yes, but shared by an organization's members | no | supported command |
| Codex | `creator_account_id` | expected yes for the same ChatGPT account. Shared by a workspace's members | **yes**, per session | rollout file the node already reads (undocumented) |
| Codex | `chatgpt_account_user_id` | expected yes, per person and account | no | credential file only |
| agy | `id_token_email` | yes, modulo case | no | credential file only |

## To settle before a design relies on it

- **A second machine.** Run the same read-only pass on blackview with the same logins. Compare without revealing the value, for
  example both machines print a short keyed hash under a one-off key the leader sends to both.
- **Codex limits on Team and Business plans.** Are they per person or per workspace? That decides whether `creator_account_id` is
  the right key or too coarse there.
- **ADR-0165 decision 1** bars "credential-file probing". Under that rule only two sources remain:
  - Claude Code's supported command, which gives the organization, not the account;
  - Codex's rollout `creator_account_id`, an undocumented field.
  agy offers nothing outside its credential file.
