# Codex's hooks on a real version, Linux, without a login (ADR-0118 decision 9)

On 2026-12-03, blackview (Linux x86_64) looked at codex-cli 0.172.0 (the standalone musl build), the version ADR-0118 names, with
**no credential at all**: a throwaway `HOME` and `CODEX_HOME` holding no auth file, an environment emptied with `env -i` (no
`OPENAI_API_KEY`), and a scratch git folder. Nobody's account was used and no turn reached a model. A run with the maintainer's login
is what is left (below).

Each hook was a small script that appended the event's name, its arguments and its standard input to a log, printed nothing and always
exited 0. The hooks were given for the run only, with `-c`, in the shape the binary's own config types name (below):

```
codex -c 'hooks.SessionStart=[{hooks=[{type="command",command="<hook> SessionStart"}]}]' \
      -c 'hooks.UserPromptSubmit=[…]' -c 'hooks.Stop=[…]' -c 'hooks.PermissionRequest=[…]' -c 'hooks.SessionEnd=[…]' \
      -c 'notify=["<hook>","notify"]'
```

## What was seen

- **`codex features list`:** `hooks` is `stable` and `true`; `plugin_hooks` is `removed`.
- **`codex --help` and `codex debug --help`** say nothing about hooks or `notify`; `-c key=value` overrides any value of
  `~/.codex/config.toml` (a dotted path, the value read as TOML).
- **The interactive start** (in a pseudo-terminal, 100×30, through `script`): the banner (`>_ OpenAI Codex (v0.172.0)`), then
  "Welcome to Codex … Choose how you want to use Codex" with **1. Sign in with ChatGPT**, 2. Sign in with Device Code, 3. Sign in
  another way. No hook review dialog came before it, and **no hook ran**: the log stayed empty. The login screen blocks everything
  after it, so whether the review dialog then appears is not seen.
- **`codex exec "say ok"`** (non-interactive) started a session (it printed the model, `approval: never`, `sandbox: read-only`, a
  session id and the prompt as `user`), then failed with `401 Unauthorized: Missing bearer or basic authentication` from
  `api.openai.com` (it does reach the network without a login; nothing of anyone's was sent). **No hook ran**, not even
  `SessionStart` or `UserPromptSubmit`, which come before the request, and **`notify` did not run**; nothing was printed about the
  hooks either. So hooks given with `-c` and never trusted are skipped silently there.

## What the binary itself names (read from its strings, not from a run)

- **Events:** `SessionStart`, `SessionEnd`, `UserPromptSubmit`, `PreToolUse`, `PermissionRequest`, `PostToolUse`, `PreCompact`,
  `PostCompact`, `SubagentStart`, `SubagentStop`, `Stop`, and `Interrupt`. There is no `Notification` hook event (the many
  `Notification` strings are the app server's protocol). So a Codex "needs you" signal would be `PermissionRequest`, as Claude Code's
  Amendment A of decision 9 also reads it.
- **Shape:** `HooksToml` and `HookEventsToml` with a `MatcherGroup` (`matcher`, `hooks`) whose handlers are an internally tagged
  `HookHandlerConfig` (`type`; a command with `command`, `timeoutSec`, `statusMessage`), much like Claude Code's settings. A
  `hooks/hooks.json` file is read too. `PreToolUse` and `PermissionRequest` can answer a decision (`PreToolUsePermissionDecision`,
  `PermissionRequestDecision`), so a hook Agora ships must print nothing, as decision 9 already says.
- **Trust:** each hook is trusted by its content: `hooks.state."<id>".trusted_hash` (and `trusted_content_hash`) in the config.
  A hook that is new or changed brings the dialog "1 hook is new or changed. **Hooks need review** · Hooks can run outside the
  sandbox after you trust them · **Trust all and continue** · **Continue without trusting (hooks won't run)**", the one the 0.167
  fixture `codex/hook_review.screen` reads as blocked.

## Against decision 9

- A hook passed with `-c` is new to Codex, so every start of an agent with Agora's hooks would meet "Hooks need review" until the
  person trusts it, and the trust is kept by content in the person's own config (a hook whose command line changes, such as one that
  names a per-agent path, is new again). The way around it, writing `hooks.state…trusted_hash` for the person through `-c`, would
  answer Codex's own safety question on their behalf; it is not proposed here.
- Not seen and still needed: whether the dialog shows after a login with `-c` hooks, what each event's standard input holds (its
  `session_id`), and what `notify` is given at the end of a turn (the fallback decision 9 names).

## A way that keeps the question with the person (agent-113's idea, to check)

If every hook command Agora gives is byte-identical for every agent and every start (`'<agora>' agent report --state working --event
PreToolUse`, the socket and the token from the environment as today, no per-agent path in the command), its content does not change,
so the person meets "Hooks need review" once, trusts it themselves, and not again until Agora's path or version changes. Whether that
holds depends on what the trust entry is keyed and hashed by, and the strings do not say:
- the key (the `<id>` of `hooks.state."<id>"`) is made at run time; no format string for it is in the binary;
- a hook carries a `source_path` (a field of its run events, beside `event_name`, `handler_type`, `execution_mode` and
  `display_order`), and the config layers include `sessionFlags`, the `-c` layer (also `dotCodexFolder`, the managed ones, cloud);
- so the key may name the hook's source as well as its event and place, and a hook given by `-c` may be keyed apart from the same
  hook in `config.toml`, or not kept at all once trusted (a session layer is not a file to write back to).

Which it is, content only or content and source, is for the run with a login: trust once with `-c` hooks, start again with the same
hooks, and read `hooks.state` in the scratch `config.toml`.

## What is left

A run with the maintainer's login, as the macOS run of Claude Code did (`2026-11-30-claude-code-hooks-macos.md`): the dialog after
login, the events and their input over one trivial turn (a few tokens), `notify`, and what the trust entry is keyed by (above). Until then no Codex hook format ships and Codex
stays on its screen and title rules. The question is in `docs/backlog/follow-ups.md` (**human**).
