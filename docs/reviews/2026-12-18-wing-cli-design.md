# Agora Wing: the command line, `agora wing` and the second name `wing` (design note, S3)

gmktec-ubuntu/agent-42, written 2026-12-17 for card t-10325 (stage S3 of
[the rename plan](2026-12-17-agora-wing-rename-plan.md); decisions in
[ADR-0188](../adr/0188-agora-wing-the-product-name-and-the-wing.md)). This is a design note only, with no code. The maintainer's
decisions, as relayed by the leader:
- the binary stays `agora`, and a second name `wing` is installed beside it;
- `agora wing …` is the main command word, forever;
- `agora node …` stays as an alias forever, and may be hidden from help later.

The counts below are from the tree at `6e8fe2f6a` (after v0.3.83).

## 1. The command tree

### 1.1 Today

`crates/agora/src/main.rs` reads at most two command words before the first flag (`split`), and `route` matches them against one
table. These twelve words follow `node`:

| Command | What it does | Who runs it |
| --- | --- | --- |
| `agora node run [--socket PATH] [--manifests DIR] [--project PATH]... [--data DIR] [--worktrees DIR] [--resume auto]` | the local service | people, and **every service unit, the supervisor and the front door** (`frontdoor::command` writes `node run`) |
| `agora node enroll --hub URL --ca FILE\|- --code CODE\|- --id NAME …` | join a hub | people |
| `agora node trust …`, `agora node untrust DEVICE_ID` | device trust | people |
| `agora node follow FILE …` | follow a hub record | people |
| `agora node typing ask\|free\|status` | ADR-0147 typing | people |
| `agora node flow status\|off\|give\|give_and_check` | the flow switch | people |
| `agora node trust-alternates PATH [--untrust]` | alternates trust | people |
| `agora node secret set\|list\|remove` | secrets | people |
| `agora node account add\|list\|use\|status\|login\|trust\|remove` | accounts (ADR-0134) | people |
| `agora node github forget\|connect\|disconnect\|post-commit` | GitHub link | people, and a Git hook the node writes (`post-commit`) |
| `agora node stdio [--socket PATH]` | the node's stdio bridge | programs |

Commands that concern the local service without the word `node`, all unchanged by this note:
- the front door: `agora`, `status`, `down`, `web`, `desktop`;
- `service install|remove|status`, `doctor`, `update`;
- `pair`, `join`;
- `confinement …`;
- the hidden `hold`, `root-step`, the start and copy steps, `acp-bridge`, `mcp-bridge`, `mcp-launch`;
- `agent report|statusline` (run by tools) and `mesh stdio` (written into agents' MCP files);
- `agent …`, `terminal attach`, `events`, `project init`.

Other facts:
- **Help.** It is one Fluent message, `cli-usage` (locales/en|tr/cli.ftl): one usage line per command, each starting with `agora`.
  `agora X --help` shows the lines whose second token names X (`Say::usage_lines` filters on the first token being `agora`).
  13 of its lines are `agora node …`.
- **Text that names the commands.** `agora node` appears in 51 lines of cli.ftl in each language, 3 of errors.ftl, 3 of tui.ftl and
  1 of web.ftl (for example `cli-node-not-running`: `Start it with "agora node run"`). It also appears in 49 lines of the manual,
  the guides, getting-started and the README.
- **Code that spells the command.** `frontdoor::command` (the node role: `["node", "run"]`) is what the systemd units, launchd plists
  and Windows services, the supervisor and the front door run. The test
  `manual_start_hint_keeps_the_literal_command_for_each_role` (supervise.rs) asserts the hint says `agora node run`.
- **Shell completions:** none exist.
- **Environment:** no variable selects a command. `AGORA_HOME`, `AGORA_LANG` and the rest are untouched (ADR-0188 decision 6).

### 1.2 The new tree

- `agora wing <word> …` for exactly the twelve words above, with the same flags and the same handler. One more, per the answer to Q3:
  `agora wing status` is the same as `agora status`.
- `agora node <word> …` reaches the same handler, forever (section 3).
- Under the second name, `wing` (section 2), the same program reads its first word so that the wing commands read naturally:

| Typed | Same as |
| --- | --- |
| `wing` | `agora` (the front door) |
| `wing run …`, `wing trust …`, … (the twelve words) | `agora wing run …`, … |
| `wing wing run …`, `wing node run …` | `agora wing run …` (accepted, never shown) |
| `wing status`, `wing agent list`, `wing hub run`, `wing update`, … (every other command) | `agora status`, `agora agent list`, … |

  This works because none of the twelve words is a top-level word today. The current top-level words are web, desktop, status, down,
  service, confinement, pair, join, agent, hub, mesh, terminal, project, events, doctor, tui, update, manual, panel, password, plugin,
  quota, remote, task, team, workspaces, history, hold, adapter, the bridges and the steps. A test keeps it so (section 4): a future
  top-level word that equals one of the twelve fails the build. This is option A; option B, where `wing` is only a name and the tree is
  `wing wing run`, is question Q1.

- In code, this is one normalising step before `route`:
  - under the name `wing`, a first word in the twelve gets `wing` put in front of it;
  - then `["wing", w]` becomes `["node", w]`.

  The table keeps one arm per handler, so the two words can never reach different code.

## 2. The second name `wing`

### 2.1 What it is, per system

| System | Form | Why |
| --- | --- | --- |
| Linux, macOS | a **relative symlink** `wing -> agora` in the same folder | An update renames a new `agora` over the old one, and the link follows it with nothing to do. It costs no space. A hard link would keep the old file's inode after an update and run the old version. |
| Windows | **`wing.exe`, a hard link** of `agora.exe` in the same folder (a copy where the folder's file system has no hard links), **refreshed by every update** | Symlinks need a privilege or Developer Mode. A `wing.cmd` shim would print "Terminate batch job (Y/N)?" on Ctrl+C, and it could not tell the program its name. |

- **What the root copy gets: nothing.** No `wing` is placed beside `/usr/libexec/agora-step/agora`. The root updater accepts only a
  destination named `agora` (`open_root_update_files`: `c"agora"`, `file_name() != "agora"`), and only services run that copy.

### 2.2 Who makes it, updates it and removes it

- **`install.sh`**:
  - It creates `wing -> agora` in the install folder only when no `wing` is there, or the one there is already this link.
  - It never replaces another program's `wing`, and says so in one line.
  - When another `wing` comes earlier on PATH than the install folder, it says that `wing` there is not Agora Wing's, and that
    `agora` works.
- **`install.ps1`**: the same rules for `wing.exe`. It is "ours" when it is a hard link of, or has the same content as, the
  `agora.exe` being replaced.
- **`agora update`, Unix:**
  - It writes to the canonical `agora`, never to the name it was started by. On macOS `std::env::current_exe()` can return the
    symlink's path, so `agora update` run as `wing update` would rename a real program over the link: `wing` would become a separate
    file and `agora` would stay old.
  - So `agora_platform::own_program()` resolves a symlink, and `agora update` additionally refuses a target not named `agora`.
  - This is the one platform change of S3. It is a risky change (update path) and needs its own review and a test on macOS.
- **`agora update`, Windows:** after `agora.exe` is replaced (the current rename-aside), `wing.exe` is renewed. The new one is a hard
  link, or a copy, of the new `agora.exe`. The old `wing.exe` is renamed aside the same way, because it may be running. If the renewal
  fails, the update still succeeds and says `wing.exe` could not be renewed.
- **Making it (2026-12-23, t-13934):** `agora update` also makes `wing` on a machine that has none, because an updated machine is an
  installed one. It does so only where nothing named `wing` is in that folder or on PATH, never beside the root updater's copy, says
  so in one line, and never fails for it. PATH must be the person's own: without a terminal, under `sudo` or in an agent it makes none.
  An update from the window replaces the program by itself; it, and a put-back, renew a `wing.exe` that is ours, as `agora update` does. The installers look at PATH too. The update that brings the first version with `wing` runs
  the old program, so that machine gets `wing` with the update after it, or by running the installer again.
- **The root updater:** unchanged (see 2.1).
- **The desktop app:** unchanged. Its packages carry no CLI (`tauri.conf.json` has no `externalBin`), and `agora desktop` starts it.
- **Service units, launchd plists, Windows services, Git hooks, agents' MCP files and hooks** keep naming the canonical `agora`
  program with `node run`, `mesh stdio`, `agent report` and so on (section 5).
- **Uninstall:** the guides' uninstall steps name both files.
- **PATH hints:** the installers' "add this folder to PATH" hint stays one hint, because both names are in one folder.

### 2.3 How the program knows its name

- **How it reads it.** It reads `std::env::args_os().next()`: its file name without the folder, and without `.exe` on Windows, compared
  case-insensitively there. `current_exe()` is not used, because Linux resolves a symlink there.
- **What the name decides:** only the word reading of section 1.2, and the command name the help and the hints print (`wing run`,
  or `agora wing run`). Nothing about security or paths depends on it. Any other argv[0], including one set with `exec -a`, reads as
  `agora`.
- **Help under `wing`.** The usage page stays one Fluent message whose lines start with `agora`. When the program runs as `wing`, the
  help shows:
  - `wing <word> …` for each `agora wing <word> …` line;
  - `wing …` for every other line.

  `Say::usage_lines` filters on the invoked name. The rewrite is a plain token swap on the line's first one or two tokens, so no
  translation duplicates a line.

### 2.4 Places that open the program by name (all stay `agora`)

These are all in `crates/agora-platform`:
- `linux.rs`: the root update's `c"agora"`, the AppArmor site profile, and the tests' `bin.join("agora")`;
- `windows.rs`: `agora.exe` in the update test;
- `winconfine.rs`: `%LOCALAPPDATA%\agora`, a data folder and not the program;
- `lib.rs`: `own_program()`.

None of them may learn `wing`. The program's real name is `agora` on every system.

## 3. Aliases and the words people read

- `agora node <word>` works forever. It is never a warning, and it never prints a note on use: no "deprecated", nothing on stderr.
- **`agora --help`:**
  - From S3 it shows the `agora wing …` lines.
  - One line after them says, in each language: "`agora node …` is the earlier name of `agora wing …`; both always work."
  - The rename plan's "hidden from help later" (after S4) removes only that line. The words keep working.
- **`agora node --help`** shows the wing lines and that same line, so a person who types the old word sees the new one.
- **Hints and messages that name a command** switch to `agora wing …` in S3. That is about 58 Fluent lines per language, plus 49
  document lines, all text only. A Turkish sentence keeps the command word `wing` in backticks and says "kanat" only in prose
  (ADR-0188 decision 5), for example: `Yerel hizmeti "agora wing run" ile başlatın.` The words "machine" and "makine" are S4's work,
  not this one's.
- **The history:** ADRs, reviews and earlier changelog entries keep `agora node` (ADR-0188 decision 9).

## 4. Tests and the guard

1. **The route table** (crates/agora/src/main.rs tests):
   - each of the twelve words routes under `node` and under `wing` to the same arm (through the normalising step);
   - the twelve and the top-level words are disjoint;
   - an unknown `agora wing x` gives the usage error like `agora node x`.
2. **The name:**
   - `invoked_as` reads `wing`, `wing.exe`, `WING.EXE` (Windows), `/x/wing` and `agora`, and anything else reads as `agora`;
   - option A's table of section 1.2, row by row, for both names.
3. **Every usage line routes.** The existing manual check, which reads command lines with `split` and `route`, covers the new
   `agora wing` lines and the guides' new commands.
4. **Help snapshots**, golden text, for `agora --help`, `agora wing --help`, `agora node --help`, `wing --help` and `wing run --help`,
   in English and in Turkish (formal "siz", the word "kanat" only in prose).
5. **Hints:** `manual_start_hint_keeps_the_literal_command_for_each_role` changes to `agora wing run` for the text. A new assertion
   checks that `frontdoor::command` still writes `node run` (section 5).
6. **Install and update:**
   - `scripts/check-release-install` creates the symlink, leaves another program's `wing` alone and says so, and runs
     `wing --version` after an install;
   - an update test: after `agora update`, `wing --version` gives the new version (Unix: the link followed; Windows: `wing.exe`
     renewed);
   - on macOS, `wing update` writes to `agora` and leaves the link a link.
7. **The guard.** `scripts/check-brand.mjs` looks for the brand `Agora` and leaves the lower-case command `agora wing …` alone, so it
   needs no change. The binary name `wing` typed in the installers, the updater and `invoked_as` counts as "the binary name" under
   AGENTS.md's naming rule. The one sentence AGENTS.md needs is that `wing` is the binary's second name (question Q4).

## 5. Risks for machines already installed

- **Units keep `agora node run`, forever.**
  - systemd units, launchd plists and Windows services run `<agora> node run` (from `frontdoor::command`), and so do the supervisor,
    the standby's partner and `agora service install`.
  - S3 changes none of those command lines, and a new install keeps writing `node run`. The reason is downgrades: `agora update
    --version <older>` puts back a program that does not know `wing`, and a unit that said `wing run` would stop the local service at
    the next boot.
  - The same holds for the Git hook (`node github post-commit`) and for `node stdio`.
- **Downgrade to a release before S3.**
  - `agora` keeps working. `wing run` then gives the old program's usage error, because the old program reads the link's name as
    `agora`, and the person can type `agora`.
  - On Windows an older updater does not renew `wing.exe`, so it stays the newer program until the next update.
  - Both are written in the guide's downgrade paragraph.
- **Another program named `wing`.** The installers never overwrite it (2.2). If it comes first on PATH, the person keeps their
  program, and `agora` still works.
- **The holder, the standby, the root updater, the root copy and the agents' configuration files** are untouched, because they all use
  the canonical path and the `node` and `mesh` words.
- **Shells that cache a command lookup** (`hash`) see `wing` only after a new shell or `hash -r`. The installer's last line already
  says to open a new terminal.

## 6. Questions (for the leader and the maintainer)

1. **Q1.** Under the name `wing`, are the twelve words top-level (option A: `wing run`, `wing trust`, while `wing status` stays the
   front door's status)? Or is `wing` only a second name for the same tree (option B: `wing wing run`)? This note proposes A.
2. **Q2.** On Windows: a hard link refreshed by every update, with a copy as the fallback (as proposed)? Or always a copy?
3. **Q3.** Does S3 add only the twelve words under `wing`? The leader's message named `agora wing status`, which does not exist as
   `agora node status` today. Should it be the same as `agora status`, or nothing?
4. **Q4.** The AGENTS.md sentence: "The binary is `agora`; `wing` is its second name, installed beside it." OK?

## Build order once the questions are answered (each a review-sized step)

1. **The words** (crates/agora/src/main.rs): the normalising step, the help lines and the line about the earlier name, the hint
   texts in both languages, the route and help tests, and the guides' commands.
2. **The name** (main.rs): `invoked_as`, option A's reading, and the help under `wing`, with its tests.
3. **The platform:** `own_program()` resolves a symlink, and `agora update` writes only to `agora` and renews `wing.exe` on Windows.
   This step is risky and needs a review and runs on macOS and Windows.
4. **The installers:** `install.sh` and `install.ps1` create the second name, with their checks.

Step 1 alone is safe to ship. Steps 2–4 ship together, so that a `wing` on disk always comes with a program that understands it.

## Answers (the leader, 2026-12-17)

- **Q1:** option A. Under `wing` the twelve words are top-level (`wing run`), and `agora wing run` works the same.
- **Q2:** yes. A hard link, a copy as the fallback, renewed by every update.
- **Q3:** yes. `agora wing status` and `wing status` are the same as `agora status`. More generally the second name is the whole
  program: `wing doctor` and `wing update` work, as every other command does.
- **Q4:** the sentence, which agent-256 applies to AGENTS.md after the maintainer's OK: "The binary is `agora`; a second name `wing` is
  the same program (argv[0]); `agora node …` remains a permanent alias of `agora wing …`."
- **Shipping.** S1 (the brand layer) ships in 0.3.84, and S2 (the flip) and S3 (these commands) ship together in 0.3.85. Step 1 is
  built and gated now, and its push waits for that release unless the leader releases it earlier. Step 3, the symlink resolution in
  `own_program()`, gets its own diff and runs on all three systems (agent-1 on macOS, agent-134 on Windows) before any push.
