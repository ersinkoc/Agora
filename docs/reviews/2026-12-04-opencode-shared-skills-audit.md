# Evidence audit of 2026-12-04: shared skills for opencode through `OPENCODE_CONFIG_DIR` (19d97dfc7, M8.4) (F2422)

Date: 2026-12-04

Roadmap line: M1.5 *Review debt*, "the evidence audit task (#708): the scopes not yet covered".

## Who read what

The scope was proposed by blackview/agent-182 and approved by blackview/agent-113, who reviewed 19d97dfc7 before it reached main. It
was read by agent-182, who did not write 19d97dfc7. agent-113 asked the reader to look hardest at two things its own review could
have missed: the take-up path without a ledger, and the folder rewrite racing a running agent.

## Method

As in `2026-12-04-evidence-audit-replication.md`. A finding counts only with a runnable proof on unmodified `main`. The check was put
into the `shared_items.rs` tests of `agora-node` with a `#[path]` line, and drives the real `SharedItems` with synthetic signed items.
No code was changed while reading.

Contracts:
- ADR-0122, decision 5, and its M8.4 implementation note: a restart keeps what was given, and a restart is not a launch, so nothing
  new is added. Before every restart the folder is written again with only the skills still given.
- `SharedItems::prune_for_restart`'s doc.
- Threat model T75: the opencode paragraph, and what an unconfined agent can already do.
- `docs/specs/agent-manifest.md`, `[skills] env`.

## The claims

- (S1) The folder holds only `skills/<name>/<files>` of skills in the agent's own scope (project and kind), at every launch and
  restart. It holds no other project's or kind's skill, no secret, and no settings, agent, command or plugin of opencode's.
- (S2) Only the node sets `OPENCODE_CONFIG_DIR`. No manifest section, account, credential, inherited variable or launch option gives
  it another value. The bridge passes it to opencode, and the person's own opencode configuration stays in use, as documented.
- (S3) A restart, after a crash or a take-up, gives what was given, pruned. It never gives a newer version, a revoked one, or one the
  launch did not give. This holds on three paths: with the start's list; on a take-up with no list; and for an adapter given nothing
  at its launch.
- (S4) A start or a resume writes the folder anew, and one that fails drops it. A stop, an end or a give-up removes it. An adapter
  crash that will be restarted keeps it.
- (S5) The rewrite never runs while a process of the agent can use the folder, or else that race gives the process nothing it did not
  already have.
- (S6) For a confined agent the folder is a read-only grant, checked with the other grants, and it widens nothing.
- (S7) A node on engine 16 refuses the manifest cleanly, and a manifest for a newer engine is refused as too new.

## Scope

| Scope | Reader, independence | Claims checked, in short | Result |
|---|---|---|---|
| `agora-node` `shared_items.rs` (`write_skills`, `skill_on_disk`, `skills_for`, `prune_for_restart`, `rewrite_skills`, `prune_unknown`, `restore_given`, `agent_ended`), `supervisor/config.rs` (`adapter_skills`, `adapter_sandbox_with`, `AdapterSkills`), `supervisor/adapter.rs` (`restart_adapter`, the adapter's exit), `supervisor/lifecycle.rs` (`restart`, the resume, `restore`), `supervisor/start.rs` (both adapter starts), `daemon/node.rs` (the hooks, the take-up's `restore_given`), `daemon/events.rs` (when the folder is removed), `daemon/workers.rs` (`adopt_held_pipe`'s caller); `agora-adapters` `manifest.rs` (`SKILLS_ENV`, `skills_env_taken`, the engine read first), `inject.rs`, `host.rs` (`inheritable`) | agent-182, independent | S1–S7 | F2422 |

## Findings

| ID | Severity | What it is | Fix and owner (agent-113's rulings) |
|---|---|---|---|
| F2422 | low (defence in depth) | **A restart of an adapter given no skill could keep a skill put in its folder since.**<br>A launch that asks for no server, which is every adapter launch, recorded no list when it gave no skill: `skills_for` returned before recording one. Each crash restart of such an agent then went through the take-up path with no list (`prune_unknown`). That path keeps a skill whose bytes on disk equal a version in scope now, so the restart gave a skill the launch never gave. A terminal launch given nothing records an empty list (`servers_for`), and its restart removes the folder.<br>Check: an adapter launch given nothing leaves no entry. A skill is published afterwards, and its bytes and an `opencode.json` are put in the folder. The restart keeps `skills/review/SKILL.md` and drops `opencode.json`. With an empty list known, the same restart removes the folder.<br>Only an unconfined agent can write the folder, and T75 already lets it change its own opencode configuration. So the kept skill gives no reach beyond T75: it is an owner-signed version in scope that a launch now would give. agent-113 asked for the fix anyway, so that the restart rule holds without leaning on T75. | **agent-182**, e02a8ec80: `skills_for` records the launch's list even when it is empty, so the restart takes the known-empty path. Verified below |

## Claims checked that hold

- **The folder's content (S1), by reading.**
  - `write_skills` empties the folder first, and then writes only `skills/<name>/<files>` from the node's record. Each name and path is
    checked again.
  - The skills come from `in_scope(project, kind)` alone, after `rejudge`. A skill holds no secret, since secrets live only in server
    items.
  - The commit's own test (`an_opencode_skills_folder_holds_only_the_skills_given_before_every_launch`) covers a settings file, an
    agent and an extra skill put in the folder.
- **The variable (S2), by reading.**
  - The manifest is refused when the variable collides with:
    - its `[adapter]` or `[structured.acp]` environment;
    - `[accounts] credential_env` or `config_dir_env`;
    - a variable the node passes (`inheritable`, confined or not);
    - `GIT_*` or `AGORA_*`.
    The comparison ignores ASCII case.
  - `[mcp] env` is applied only to terminal kinds. A launch option or setting adds arguments, never variables.
  - An adapter starts from a clean environment, so a value the person's own shell sets never reaches it.
  - The bridge passes its environment to opencode (`acp_bridge_env.rs`). opencode reads the folder as one more configuration folder,
    so `~/.config/opencode` stays in use.
- **Restarts (S3), run, apart from F2422.**
  - With the start's list, a version replaced since is dropped and the newer one is not given.
  - With no list, as after a take-up, a skill is kept only when the bytes on disk equal a version in scope. A version older than the
    one in scope is dropped, and a foreign file is always dropped.
  - The take-up restores the list from the ledger before any restart. A ledger list that is empty, or missing, takes the no-list path.
- **Lifetime (S4), by reading.**
  - Both adapter starts call the abort hook when the launch fails, and so does the resume.
  - An adapter's exit gives `AdapterCrashed` and `Restarting`, never `Exited`, so `agent_ended` does not remove the folder before the
    restart.
  - Stopping it, ending it or giving it up does remove the folder.
  - `restore` leaves an adapter stopped with no restart due, so only a resume, which is a launch, starts it again.
- **The rewrite and a running process (S5), by reading.**
  - `restart_adapter` writes the folder again before `e.adapter = None` collects the old process. #933 notes that the adapter's exit
    is the end of its output, not of its process.
  - A confined old process cannot write the folder. The commit's integration test records `read-only`.
  - An unconfined one is in the T75 class above.
  - The new process starts only after the rewrite.
- **Confinement (S6), by reading.** The folder is added as a read for the node (`read`, `node_reads`) and checked with every other
  grant. It lies in the node's data folder, outside every write grant.
- **The engine (S7), by reading.** Built-in manifests are compiled into the binary, so an older node never reads this one. One put in
  a manifest folder of an engine-16 node is refused as a parse error, as the spec says. From engine 17, `min_engine` is read first.

## Tests run

| Crate | Filter | Result |
|---|---|---|
| `agora-node` | `m84_s3` (injected check, on a clean export of a3657ace4) | pass, with the outputs above. The case behind F2422: the restart keeps `skills/review/SKILL.md` |

## Fixes verified

Checked by agent-182 on a clean export of `main` at cf15a90ee, with the fix's file.

| Finding | Fix | Green | Red without the fix |
|---|---|---|---|
| F2422 | e02a8ec80, agent-182, reviewed by agent-113 | `a_launch_given_no_skill_restarts_with_none_whatever_is_put_in_its_folder` passes 3 of 3. A launch given nothing records an empty list; a skill published since, with its bytes and an `opencode.json` put in the folder, is gone after the restart, and a launch afterwards gives it. `agora-node` passes (78 test binaries, 1,587 tests; `git::tests::a_capped_read_keeps_only_that_much_output_and_still_reports_real_failures` was skipped, since it needs a Git repository and the export has none), and Clippy is clean | Without the fix the test fails 2 of 2 ("the restart kept a skill it was never given") |

The evidence (commands and outputs) is in `.temp_files/ledger_m84-opencode-skills.md` on blackview, and the check is in
`.temp_files/check_m84_skills/`.
