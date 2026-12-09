# Evidence audit: shared skills and MCP servers through the hub (t-5148)

2026-12-09, blackview (agent-205), on main f8c4d2e5c. Method: the evidence-audit round of M1.5. A finding needs a red proof
against a cited contract. Finding ids F2500–F2509 were taken for this round.

**Result: one finding, Low, fixed (F2500).** The node took a `SKILL.md` header line led by a Unicode space other than a space or a
tab (a no-break space, an em space) as blank or as a comment; YAML reads it as a third key. That key always starts with that space,
so it can never be a key a tool acts on, such as `allowed-tools`, but the check now reads blank lines as YAML does and fails closed.
Every other path below holds on the code as read, with one boundary: the real tools' header readers were not run (see F2500).

## Contracts read

- ADR-0122 with Amendments A (the launcher gives a shared server its secrets), B (Codex's plugin cache) and C (one MCP file).
- ADR-0133: run-scoped launch bindings, restarts within a run, recovery after a node restart, the URL bridge.
- ADR-0084: the secrets a node holds (`{secret:NAME}`), which never leave it. ADR-0020: the hub cannot widen node policy.
- The threat model's rows T75 (shared items) and T81 (the URL bridge).

## The questions and the paths probed

**Q1. Can a published skill or server write outside the agent's own folder, or overwrite another agent's or kind's configuration?**
No.

| Path | What holds |
|---|---|
| `agora-protocol/src/share.rs` `check_item`, `valid_skill_path`, `portable_part`, `check_skill` | A skill's name is `[a-z0-9-]`, at most 64 bytes, and no Windows device name. Each file path is relative: `/`-separated parts of `[A-Za-z0-9._-]`, none empty, `.` or `..`, no part a device name or ending in `.`. Paths are unique compared without case. Content is UTF-8. At most 64 files and 1 MiB. Hub (`shares.rs` `apply`) and node (`shared_items.rs` `judge`) both run these rules. |
| `agora-node/src/shared_items.rs` `write_skills` | Checks every name and path again before writing. Files are written below `<folder>/skills/<name>/` only, owner-readable only. The folder is removed and written whole at each launch and before each restart. A Codex plugin folder must be `agora-shared/shared-with-agents-<word>`, or nothing is removed or written. |
| `write_skills`, layouts | The plugin manifest (`.claude-plugin/plugin.json`, `.codex-plugin/plugin.json`) is written by the node from its own words. An item's files sit one folder below it, so they cannot replace it. opencode's and WrongStack's folders hold `skills/` only, so an item cannot reach a configuration file read at their root. |
| `skill_policy_ok` (Codex) | `SKILL.json`, anything under `agents/` and any dot-file are refused, compared without case. |
| `judge`, `reserved_name` | No server may be named `agora-mesh`, for any kind, so a shared server never takes the mesh server's place in a kind's one file (Amendment C). |

**Q2. Can a definition make the node run a command or reach a URL its policy doesn't allow, or have a secret filled for an agent or
project it isn't shared to?** No.

| Path | What holds |
|---|---|
| `shared_items.rs` `judge` | Checks the signer against this node's own trusted devices (`remote_grant_term`), the content hash, the rules and the newest `issued_ms` the node has seen (kept on disk). Then policy: `share.items`, `share.mcp_commands` (the exact program string), `share.mcp_urls`. Run again for the items in use at every poll and at every launch (`rejudge`). |
| `judge`, `loads_code` | A shared server's environment may not set a loader's or interpreter's variable (`LD_*`, `DYLD_*`, `NODE_OPTIONS`, `PYTHONPATH`, `PATH`, `BASH_ENV`, `JAVA_TOOL_OPTIONS`, `NPM_CONFIG_*` and others). Names are compared without case, for Windows. |
| `share.rs` `check_mcp` | `{secret:` in a program's arguments is refused, since a command line is readable by every user. A URL with user information is refused. |
| `servers_for` | A server whose environment or headers name a secret is given only as the launcher or the bridge. The node's `share.secrets` must list every secret and the store must hold it. A URL server with secret headers also needs its exact origin in `share.secret_urls` (`https_origin`) and an agent not kept offline. A `{secret:NAME}` in a URL is never filled (no `fill_secrets` on a URL), so its text reaches no secret. |
| `SharedItems::launch` (`mesh_server.rs` `launch_reply`) | Answered only on the agent's own socket, for a launch id whose binding names that agent and that item (`unknown_launch` otherwise). Each binding names the item's version, project and kind. Only the id in the agent's current file is live. Before each instance: one at a time, 5 s after a bad end, at most 6 a minute, and the item judged again. |

**Q3. Can the URL bridge be reached by another local process or another agent, and does it forward only to the declared URL?** It
is only the agent tool's own child (standard input and output), and it forwards only there.

| Path | What holds |
|---|---|
| `agora/src/mcpbridge.rs` `host_port`, `prohibited` | `https://` only, no user information. The bridge resolves the name itself and keeps the first public address. Refused: loopback, private, link-local, 100.64/10, multicast, documentation, benchmarking, 0/8, 240/4, 192.0.0/24, ULA, site-local, NAT64 (`64:ff9b::/32`), and IPv4 inside mapped, compatible and 6to4 forms. |
| `curl_args`, `config` | A fixed system `curl` with a cleared environment, `-q`, `--noproxy *`, `--proto =https`, `--max-redirs 0`, and `--resolve` to the checked address. The URL, headers and message go on `curl`'s standard input, each through `config_quote` (backslash, quote, CR, LF and tab escaped). Headers are tokens, with no CR, LF or NUL in a value. |
| `carry` | Of the server's answer only `Mcp-Session-Id` is sent back: at most 256 bytes of printable ASCII, then quoted. A server cannot add a `curl` option or another destination. |

**Q4. Is an unshared or removed item taken out of a running agent's bindings, as ADR-0133 says?** Yes, for what the node controls.
A plain server started by the agent's tool keeps running until the agent restarts (ADR-0122 decision 7).

| Path | What holds |
|---|---|
| `rejudge`, `LaunchesHeld`, `launch_notice` | An item removed, replaced, no longer trusted or out of policy gets no new instance. The launcher or bridge holding one is told to close it. A newer version the hub lists stops the version in use, even before it is fetched. |
| `prune_for_restart`, `kept_servers_file` | Before a restart, the servers' file, the skills folder and the started-with list lose what a launch now would not give; nothing is added. A run taken up from the holder keeps only bindings taken back for the same run. |
| `recover` | A binding taken back after a node restart grants nothing until the hub's list has been read since the restart. |

**Q5. Does the hub keep only the owner's signed word?** Yes. `shares.rs` `apply` checks: the item's rules and the hidden text, the
content hash, a signature by one of the owner's unrevoked devices, and `issued_ms` newer than the stored word and at most 5 minutes
ahead. Publishing, removing and listing with content are routed only for the owner (`dispatch.rs`, its route test); a window cannot
fetch an item (`ShareItemGet` is refused to clients; a node asks through `node_calls.rs`). The hub cannot make an item up: each node
checks it against its own trusted devices.

## F2500: a skill header the node gives, read by a YAML parser (Low, input-handling, fixed)

- **Contract.** ADR-0122 step 5 (review of 5c7c1410): a skill is given only when its `SKILL.md` header holds only `name` and
  `description`, because a tool may read more keys from it (the tools allowed without asking).
- **Question.** `skill_header_ok` reads the header line by line. A YAML parser, which is what a tool reads it with, might find a key in
  a header the node accepted.
- **Probe.** A temporary test in the audit export, `crates/agora-node/tests/evidence_f2500_skill_header.rs`, runs 24 crafted
  headers through the three gates a skill passes before it is given: `check_item`, `check_item_shown` and `skill_header_ok`. Then
  `.temp_files/prove_F2500_skill_header.py` parses each header with PyYAML. PyYAML is a YAML 1.1 parser, so it also breaks lines at
  U+0085, U+2028 and U+2029. The header is taken as front matter usually is.
- **Cases:**
  - other line breaks: U+2028, U+2029, U+0085, a lone CR, CRLF;
  - `...`;
  - tab and space continuations;
  - a nested or flow value;
  - comments behind a no-break or em space;
  - `key:value` without a space;
  - multi-line quoted and literal values;
  - a key with a trailing space;
  - a fence with a trailing space;
  - a BOM;
  - anchors and tags;
  - an explicit `?` key inside a value.
- **Result: confirmed, twice.** Two headers were given and still held a third key when PyYAML read them:
  - `"\u{a0}#x: y"` gave the key `"\xa0#x"`;
  - `"\u{2003}#allowed-tools: Bash"` gave the key `"\u2003#allowed-tools"`.

  The proof printed `CONTROL OK`, then `PROBLEM CONFIRMED`, and exited 1. Every other case held.
- **Root cause.** `skill_header_ok` (`crates/agora-node/src/shared_items.rs`) skipped a line when `str::trim` left it empty or
  `trim_start` left it starting with `#`. Both strip every Unicode white space. YAML counts only a space and a tab as blank, so a line
  led by another space is a plain key there, and `#` after it starts no comment.
- **Impact, and why Low.** The contract says only `name` and `description`, and a third key was there. Under a YAML parser that
  key starts with the non-ASCII space, so it can never equal a key a tool reads, and the value of `name` or `description` does not
  change. Reachable by any owner-signed skill. The rating holds for a strict YAML reader only: see the boundary below.
- **Fix.** Blank and comment lines are found by trimming only spaces and tabs. A line led by another space now goes to the key check,
  and that refuses it. No other line changes, and indented continuations keep their rule.
- **Regression test.** In `a_skill_header_names_only_the_skill_and_when_to_use_it`, three refused headers: the proof's two, and a
  line of U+3000 alone. One accepted header: an indented comment holding a no-break space. Red before the fix
  (`shared_items.rs:3788`, the `\u{a0}#x: y` header given), green after.
- **Why the other cases hold.** U+2028–U+202E are in `agora_core::text::HIDDEN`, and U+0085 and CR are control characters, so
  `check_item_shown` refuses them before the header is read. Every unindented line must start with `name:` or `description:`, and an
  indented line can only continue the value above it.
- **Boundary: the tools' own readers were not run.** Only PyYAML read the headers. The node gives four headers that PyYAML cannot
  parse at all: an indented `allowed-tools:` line after a key (`tab_continuation`, `space_continuation`), `description:b`, and an
  explicit `?` key inside a value. Under a strict reader they give no key. Whether each tool's reader is strict was not shown:
  - Claude Code's bundle has a retry for a header that fails to parse: its text says the header "parsed only after a retry that
    changed its line endings and quoted values". It is compiled, so the retry could not be read. `claude plugin validate` (2.1.340, run
    offline on folders shaped as the node writes them) does not read a skill's header keys, so it gave no signal. Running the agent
    itself needs a real account, which audit probes do not use.
  - Codex (0.174.0) is a compiled binary. Its open source, as remembered and not checked against this build, parses the header with
    `serde_yaml` with no retry, and its skills have no `allowed-tools`.
  - WrongStack and opencode were not checked.

  The follow-up "A shared skill's header lines that only a lenient reader takes as keys" holds what is left.

## Not reproduced or not pursued

- **The origin check against `curl`.** `https_origin` and `host_port` split the authority at `/?#`, as `curl` does, and refuse any
  `@`. No URL found reads as an allowed origin to the node but as another host to `curl`, and `--resolve` pins the checked address.
- **A Codex agent planting a link at `~/.codex/plugins/cache/agora-shared`.** The node would then write and remove its own plugin
  folder through that link. An agent able to write there already holds the user's whole Codex home (`config.toml`), and the node only
  ever writes or removes a folder named `shared-with-agents-<agent>`. No boundary is crossed.
- **A dead server whose launcher dropped is not held to the 5 s pause** (`launch`: no `failed_at` when the end was never said). The
  budget of 6 starts a minute still bounds it, and ADR-0133 names only failed starts the launcher reported. Not a finding.

## Validation

Run on blackview (Linux), in the audit export on main f8c4d2e5c. Its own target, since a shared one reused another export's build.

- Proof, before the fix, twice: `F2500_OUT=… cargo test -p agora-node --test evidence_f2500_skill_header -- --nocapture`, then
  `python3 -I .temp_files/prove_F2500_skill_header.py …`. Both runs printed CONTROL OK and PROBLEM CONFIRMED, exit 1.
- Regression test before the fix: `cargo test -p agora-node --lib a_skill_header_names_only_the_skill_and_when_to_use_it` FAILED,
  panicking at `shared_items.rs:3788` on `"---\nname: r\ndescription: x\n\u{a0}#x: y\n---\n"`. After the fix: ok.
- Verifier, 3 runs in a row, each `FIX VERIFIED`, exit 0. It ran `evidence_f2500_verify.rs`, then
  `.temp_files/verify_F2500_skill_header.py`, on four refused headers (the proof's two, U+3000 alone, two no-break spaces before `#:`)
  and four given ones (plain; an indented comment; a tab-only line; a spaces-only line with a comment).
  The permanent test's accepted case leaves out the tab-only line, since PyYAML cannot read it (see the boundary).
  - Its first version wrongly also required every given header to parse. A tab-only line is a PyYAML error, which gives no key, and the
    node accepted it before the fix too. The verifier now checks what the proof checks, and the 3 runs were taken after that change.
- Proof after the fix: CONTROL OK, PROBLEM NOT REPRODUCED ("none of 12 given headers holds another key"), exit 0.
- `cargo test -p agora-node --lib --no-fail-fast`: 1440 passed, 0 failed, 11 ignored.
- `cargo clippy -p agora-node --all-targets -- -D warnings`: no warnings. `rustfmt --check` on `shared_items.rs`: clean.
- The temporary tests `evidence_f2500_skill_header.rs` and `evidence_f2500_verify.rs` and the Python scripts stay in the audit export.
