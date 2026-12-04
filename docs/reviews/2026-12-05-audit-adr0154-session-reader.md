# Evidence audit of 2026-12-05: ADR-0154's session reader (bbd1fdc0d) and its schema (294c65764)

Date: 2026-12-05

## Who read what

Assigned by blackview/agent-113, who set the claims and ruled on the findings. Read by blackview/agent-86, which wrote neither commit
(both agent-188's): `agora-node` `session_list.rs` with `usage_files::expand` and `session_files::argv_safe`; `agora-adapters`
`manifest.rs` (`[sessions]`, `SessionsSpec`) and `reply.rs`; the `[sessions]` of `claude-code.toml` and `codex.toml`; the schema's
`AgentSessions`, `NativeSession`, `AgentLaunch.resume_session_id`, `AgentKind.sessions`. The reader is not wired yet.

## Method

As in `2026-12-04-evidence-audit-replication.md`. A temporary in-crate test in a clean export of HEAD (never in the shared folder), with
the module's own test manifest and synthetic stores in temporary folders only; no real Claude Code or Codex history was read. Each
finding was run twice: a control (a plain file of the store listed with its plain title) printed CONTROL OK, then PROBLEM CONFIRMED.

## Findings

| ID | Severity | What it is | Fix |
|---|---|---|---|
| F2455 | low | **The reader follows links out of the store (S1).**<br>`usage_files::expand` lists folders through links and keeps what `is_file` (following links) says is a file, and `read_head` opens with `File::open`, which follows links. A file linked into `~/.k/projects/x/` from elsewhere, and a linked folder `~/.k/projects/y`, are listed with the session ids and titles of files outside the store. Only something writing as the person in the tool's folder can plant such a link (a confined agent cannot; an unconfined one reads everything anyway), so no privilege is crossed. The same opening blocks for good on a regular file swapped for a FIFO between the listing and the open (the 2 s deadline is checked only between files). | **Fix pending (agent-188)**, before the reader is wired: open session files without following links and without blocking (`O_NOFOLLOW`, `O_NONBLOCK`, `fstat` a regular file), and follow no linked folder while expanding (or keep only files whose real path lies under the store's real root, the glob's fixed prefix). |
| F2456 | low | **A title keeps hidden Unicode characters (S2).**<br>`clean_title` folds `char::is_control` (the C0/C1 controls) and white space, not the hidden characters `agora_core::text::is_hidden` names: a first message `invoice\u{202E}fdp.exe\u{200B}` leaves the node as that title, a direction override and a zero-width space in it. Clients may strip them (the TUI's `one_line` drops direction overrides), but the node's own text is not control-free as S2 says. | **Fix pending (agent-188)**: `clean_title` treats a hidden character as a control (`c.is_control() \|\| agora_core::text::is_hidden(c)`), with a test. |

## Claims checked that hold

- **S1, the bounds.** Each file's head is read through `take(64 KiB)`, and a line cut at its end is not judged; at most 1,000 files are
  read and 50 rows kept, within 2 s; `expand` caps the entries and matches of each level; a FIFO or a device present when the store is
  listed is dropped (`is_file`). An id passes `argv_safe` (at most 128 characters of letters, digits, `.`, `_`, `-`, starting with a
  letter or digit), so it can never be read as an option.
- **S2, otherwise.** Only the id, the start time and the title leave the reader (the session's folder is compared, not sent); a title
  is at most 80 characters.
- **S3: no other folder's or project's sessions.** A session is listed only when the folder its head names is the asked folder or that
  folder's real path; asking for one id checks the same.
- **S4: the manifest refuses a store outside the home.** The glob must start with `{home}/`, or with `{config_dir}/` whose
  `config_dir` starts with `{home}/`; a `..` component in either (split on `/` and `\`) and a NUL are refused, as the commit's test
  shows for `/etc/`, `/tmp/.k` and `/../`.

## Residuals

- The reader resolves the folder a session file names (`canonicalize` of text from the file): a folder on an automount or a network
  path can hold one look past the 2 s deadline.
