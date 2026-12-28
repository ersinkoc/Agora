# Agent package list (ADR-0087, rungs 2 and 3)

A signed list says which agent programs (Claude Code, Codex, a Node runtime, ...) a node may offer to install, and how. This is the
**data and its verification** (rung 2); rung 3, at the end of this page, installs one entry kind from the command line. No protocol
message and no schema change. Code: `crates/agora-adapters/src/agent_packages.rs`. Fixtures: `crates/agora-adapters/tests/fixtures/agent-list/`
(a FAKE list signed by a public seed; fixtures are only added, never edited).

## The envelope is ADR-0044's
The file is the same envelope as the adapter index: `{"payload": "<json text>", "sig": "<hex Ed25519 over the payload bytes>"}`.
`registry::open_signed` is the one check for both lists: signature under the root key pinned on the node, `now < expires_ms`, and
`version >= last seen` (rollback). The first-party list is signed by the release key of ADR-0019/0034 in its own form (below); a
third-party list is a source added only on the node (`agora agent source add`, a later rung), never from the hub. The envelope text is at
most 1 MiB.

## The first-party list (ADR-0142 Amendment B)
A release publishes the first-party list as two files beside its manifest: `agora-agent-list.json`, the payload exactly as
`scripts/build-agent-list.sh` writes it (`version` = the release's `published_ms`, `expires_ms` 180 days later), and
`agora-agent-list.json.sig`, an SSHSIG by the release key under the namespace `agora-agent-list` (`ssh-keygen -Y sign -n
agora-agent-list`), so a manifest's or a file's signature never passes for it, nor its for them. The release workflow signs it with the
manifest and fails the release if it cannot; without the release key it publishes no list at all.
`agent_packages::verify_first_party_list` checks it: the signature under the node's pinned release key (`<AGORA_HOME>/release-key`, else
the key the program carries; a pin file that is not a key refuses, never the built-in key in its place), the payload's size, every check
of a payload above, its expiry, its version against the newest first-party list this machine accepted, and its version at most one day
ahead of the machine's clock (`future`), so a list signed far ahead cannot move the record past every later list. A machine that has
accepted no first-party list yet (a fresh install, or its record removed) takes any list that opens and has not expired, so one up to
180 days old.
- `agora update` takes the new release's list after the program is replaced (`agent_install::keep_first_party`); on the newest release
  already, it takes that release's list once the kept one is a day old, so a machine that is never behind still gets a list before
  the kept one runs out (`--check` takes nothing). A list that does not open, or that is there without a signature that can be
  fetched (`no_signature`), is reported and not kept. A clean HTTP 404 for the payload means there is no list. A transient fetch
  error is reported (`fetch_failed`) and leaves the kept list in place. The command still succeeds after a successful program update.
- `agora hub releases add` keeps the list beside the manifest when the release has one, checked under the hub's pin; one that does not
  open, or that is there without its signature, refuses the release (`update.signature`, `what` = `agent_list`). The hub may keep a
  release without a list after a clean HTTP 404 for the payload. Any other fetch failure leaves the release unkept so it can be
  retried. The hub offers a kept list to its nodes in their `ReleaseList` answer (`ReleaseEntry.agent_list`, `agent_list_sig`;
  `docs/specs/protocol.md`, "Node updates from the hub"). A node asks once a day and keeps it as above. The hub can withhold a newer
  list or offer an older one, while the node's signature and version checks protect the list it accepts.
- The node keeps it as one file, `<AGORA_HOME>/agent-list-first-party.json` (`{"payload", "sshsig"}`, owner-only), written only when the
  list opens, so a refused list never replaces a kept one. Its own version record is `agents/first-party-list-state.json`, under the
  same rules as the owner's (`list-state.json`): it only goes up, and a record that cannot be read refuses every first-party list. The
  install lock covers reading the preceding list, writing its durable replacement and advancing the version record. A failed
  write leaves the record where it was. If the record write fails, the node tries to restore the preceding file under the same lock.
- The list the node offers from: the owner's own list when the owner added one (`agora agent source add` stays the machine's choice),
  else the first-party list, opened again at each use, so one that expired, whose pin changed, or that is older than its record offers
  nothing (`agent.install.index_invalid`).
- `agora doctor` says how many days the kept first-party list has left (`agent-list`), warns under 30 (`agent-list-expiring`), and warns
  when it expired or does not open (`agent-list-expired`, `agent-list-refused` with the reason). When the record is ahead of the kept
  list or cannot be read (`agent-list-record`), it names the record's path: the owner removes it and runs `agora update` to start again,
  and the list taken then is accepted as the first. It only reads; it never writes the record.
- **The second list (ADR-0142 Amendment C).** A release from 0.3.71 on may also publish `agora-agent-list-2.json` (format 2, every
  entry of the first plus the `archive-tree` ones) and its `.sig`, an SSHSIG under `agora-agent-list-2`
  (`verify_first_party_list_2`). It goes every way the first goes, on its own: `agora update` takes it beside the first
  (`keep_first_party_2`; a clean 404 is none); `agora hub releases add` keeps it beside the first under the hub's pin, refusing a
  release whose second list does not open (`update.signature`, `what` = `agent_list_2`); the hub hands it to its nodes in
  `ReleaseEntry.agent_list_2` and `agent_list_2_sig`, after the first and before the rule list, left out first when the answer would
  grow too large; the node keeps it as `<AGORA_HOME>/agent-list-first-party-2.json` under its own record
  `agents/first-party-list-2-state.json`. A node that holds it offers from it; one that cannot open it offers from the first, which the
  second never replaces. An older node or hub never fetches it, so it never learns of a tree.

Payload (unknown fields refuse the list; so do duplicate publisher ids, unknown publisher fields, and the same key twice anywhere inside an entry, because two readers of a signed entry must see the same entry):
```json
{ "version": 7, "expires_ms": 2000000000000,
  "publishers": [ { "id": "official", "key": "<64 hex>", "revoked": false } ],
  "agents": [ <entry>, ... ] }
```
At most 256 publishers and 256 entries. A revoked publisher's entries load (so the owner can be told why) but `AgentList::offer`
refuses them (`agent.install.revoked`). An entry naming a publisher the list does not declare refuses the whole list.
**One invalid entry refuses the whole list**, with the entry's index, name and a reason code: a signature says who wrote an entry, not
that it is safe to act on. Two entries with the same `name` and installer kind refuse the list; one `name` may have entries of different
installer kinds (the node picks by platform in a later rung).

## Entry
One entry per agent program and installer kind. Unknown fields are refused. `name` is the agent kind and must equal a manifest's `kind`
(`AgentList::without_manifest` lists the ones that do not; the entries are private to `AgentList`: read them with `names()` and `offer()`, which is the revoked-publisher gate; the user-level Node entry is the expected exception, decided by the caller).

| Field | Rule |
|---|---|
| `name` | `a-z`, `0-9`, `-`, `_`, at most 64 (the same rule as adapter names) |
| `display` | 1 to 80 characters, no control, format, bidirectional, separator or private-use character |
| `changelog`, `homepage` (and every download URL) | `https://` only, at most 500 bytes; the host is a DNS name of at least two labels (`a-z`, `0-9`, `-`), whose last label is not all digits nor `0x` and hex digits (`127.0.0.0x1` is an address), and not `localhost`, `*.local`, `*.internal`; no IP literal, no userinfo, an optional port 1 to 65535; no whitespace, quote, backslash, angle bracket or non-ASCII. **This is syntax only.** Rung 3, which downloads, MUST also refuse a name that resolves to a private, loopback or link-local address, validate the port again, and refuse a redirect to a non-https scheme or to another host |
| `publisher` | an id declared in `publishers` |
| `version` | the one exact version this entry installs: `major.minor.patch`, optional `-pre`/`+build`; no tags, ranges or carets |
| `version_policy` | `pin`: exactly `version`. `track`: `version` is the newest the list names (a new list moves it). `range`: also `min` and `max` (exact), and `min <= version <= max` compared on major.minor.patch. `min`/`max` on `pin` or `track` are refused |
| `provides` | 1 to 4 executable names left on the agent's path: `A-Za-z0-9._-`, no leading `.` or `-`, never a shell, interpreter or package-runner name (`registry_convert::PACKAGE_RUNNERS`) under any extension (`.exe`, `.cmd`, `.bat`, `.ps1`, `.com`, case-insensitive, repeated: `node.exe`, `pwsh.ps1`, `bash.exe.bat`), and the same rule applies to `cmd` and to the converter |
| `verify` | `{ "args": [...], "regex": "..." }`. `args`: at most 4, each at most 32 characters of `A-Za-z0-9._=-` (so `--version` is fine; a space, quote, `$`, `;`, `|`, `&`, `/` is not). `regex`: at most 200 bytes, compiled by the `regex` crate (linear-time, no backreferences) with a 100 000-byte compile limit and nest limit 20; a pattern that matches the empty string is refused because it would verify nothing. A pattern that matches any non-empty output is still allowed, so a `verify` match alone proves little: a passing `verify` also requires the executable named in `provides` to exist in the agent directory (rung 3 checks both). The version output is matched on its first 4096 bytes only |
| `installer` | one of the four below |

Installers (a closed set; an entry never carries a script the node runs):
- `npm-global`: `package` (an npm name, `name` or `@scope/name`, no URL, git, alias or tag syntax) and `integrity` (`sha512-` and 86
  base64 characters then `==`). The version is the entry's `version`.
- `binary-download`: `platforms`, a map from `<os>-<arch>[-musl]` (`linux-`, `darwin-` or `windows-` first; at most 16) to
  `{ url (https), sha256 (64 lower-case hex), cmd? , signature_url?, signature_key? }`. `cmd` is a relative path in the archive (no `..`,
  no drive, no absolute path, never a shell or interpreter). `signature_url` and `signature_key` (a name) come together or not at all.
- `package-manager`: `manager` in `brew`, `scoop`, `winget` (user-level modes only; others are not in the set) and `package` (letters,
  digits, `._-/@+`, no `..`, no leading `-`).
- `vendor-script`: `url` (https), `sha256` and `interpreter` in `sh`, `powershell`. There is no form without the hash.
- `archive-tree` (ADR-0142 Amendment C; a format-2 list only, see below): `platforms`, as for `binary-download`, to `{ url (https,
  a `.tar.gz`), sha256, root, entrypoint, files: [{ path, exec? }], signature_url?, signature_key? }`. `root` is a folder in the
  archive and each `path` is relative to it, both under the rules of `cmd` (no `..`, no drive, no absolute path; plain names of
  letters, digits and `._-+`, not starting with `-`); 1 to 256 files, unique even with case folded (and never a file where another's
  folder is), at most 16 folders deep. `entrypoint` is a listed file with `exec` whose name is the entry's single `provides` name
  (`.exe` added on a `windows-` platform), never a shell or interpreter. The download's hash (and its signature) covers every file,
  so a file carries no hash of its own.

**The second format (ADR-0142 Amendment C).** A payload with `"format": 2` (the release's `agora-agent-list-2.json`, signed under its
own namespace `agora-agent-list-2`; or an owner's list) holds every entry a first-format list may, plus `archive-tree` entries. Its
reader **skips** an entry whose installer kind it does not know (`AgentList::skipped`: listed as not offered here, detail `format`)
and still refuses a malformed entry of a kind it knows, and every other check of a list, so a later kind needs no third file. Any
other `format` value refuses the list. The release's first list has no `format` and the second exactly `2`, so neither payload opens
as the other; `scripts/build-agent-list.sh` writes both from the same reviewed entries (`assemble_list`, `assemble_list_2`). An
`archive-tree` entry in a first-format list is `bad_installer`.

Stable codes (`agent_list.*`): `not_object`, `unknown_field`, `missing_field`, `bad_name`, `bad_text`, `bad_url`, `bad_version`,
`bad_policy`, `bad_installer`, `bad_hash`, `bad_token`, `bad_regex`, `too_many`, `bad_platform`, `bad_command`, `forbidden_executable`.
They are the machine detail for `agent.install.index_invalid` when a rung that shows them is built; no window text exists yet.

## The converter (ADR-0092) and this format
`registry_convert` writes a **draft** package file per registry agent. It is reviewed in a pull request, and a reviewer turns it into
entries of the signed list. The two do not fork; the differences, all deliberate:

| Converter draft | Signed-list entry |
|---|---|
| `installers`: an array in one file | one entry per installer kind (same `name`) |
| `binary-download` with `platforms` of `{url, sha256, cmd, env_names_not_copied}` | the same installer; `env_names_not_copied` is a review aid and is dropped; a platform without a `sha256` (`installable = false`) is left out, never guessed |
| `npx` and `uvx` installers (`installable = false`, `no_integrity_hash`) | `npm-global` needs the registry's `integrity` value, added at review (`npx --yes` is the *launch* the L2 manifest keeps, not the install); `uvx` has no installer kind yet, so such an agent is "not offered here" |
| `args` (the ACP arguments) | not in the entry: they belong to the manifest's `[structured] acp.argv` |
| `name = registry-<id>`, `tested`, `source`, `skipped`, `_generated` | `name` is the manifest `kind` (so `registry-<id>`); `source.website` becomes `homepage`; the rest stays draft-only |
| (none) | added by review: `publisher`, `changelog`, `version_policy`, `provides` (the converter's `provides` is reused), `verify` |

`tests/agent_packages.rs::converter_output_fits_the_entry_format_after_review` runs a real converter fixture (`goose`) through this
parser to keep the two aligned.

The drafts for the whole registry are committed as `manifests/agents/registry/<id>.package.json` (unsigned review drafts, never
entries). A reviewed entry is committed under `manifests/agents/list/` as `<name>.<installer>.entry.json`, with the publishers in
`publishers.json`; `scripts/build-agent-list.sh VERSION EXPIRES_MS OUT [OUT2]` (`assemble_list`, M2.9) writes the first-party list's payload
(and with OUT2 the second list's, ADR-0142 Amendment C: every entry, the `<name>.archive-tree.entry.json` ones included, which the
first leaves out; the release workflow signs it under `agora-agent-list-2`)
from them: the same bytes on every run for the same files (no time is read; publishers sorted by id, entries by name and installer
kind, keys in order, one trailing newline), and every entry passes the node's own checks or nothing is written (a draft as committed
never does: `tests/agent_packages.rs`). It prints the payload's SHA-256 for a second person to compare, and signs nothing itself: the
release workflow signs its output (see "The first-party list" above). The first reviewed entry is Claude Code (`claude-code.binary-download.entry.json`, from the vendor's npm platform packages; its `.review.md` beside it records the checks, among them `scripts/check-agent-list-sizes.sh`, which fails an archive over the node's download cap and names one over 80% of it; `scripts/local-ci.sh` runs it before a release), under the one publisher `agora`, whose key is the release key's (ADR-0087, "The first reviewed entry"). Two shapes of real entries: uvx's own `name@version` pin is read as
`name==version`; a `binary` whose program has a different name on each platform (`tool-linux-amd64`, `tool-windows-arm64.exe`) gets
`provides = [<registry id>]`, the one name the installer leaves on the path for all of them, and the manifest runs that name (the
arguments must still be the same on every platform, else `registry.inconsistent_command`). An entry the registry's own
`quarantine.json` names is skipped (`registry.quarantined`), and a `repository`, `website` or `license_url` that is not an `https://`
address under the URL rule above refuses the entry (`registry.bad_url`). A `binary` entry whose program (or, with per-platform names,
whose registry id) is a package runner or fetcher (`registry_convert::PACKAGE_RUNNERS`: `npm`, `pnpm`, `yarn`, `uv`, `uvx`, `npx`,
`pipx`, `bunx`, `go`, `docker`, `podman`, `corepack` and more) is refused (`registry.forbidden_executable`); the same rule refuses such a
name in a signed-list entry's `provides` and `cmd`. The registry's `quarantine.json` is required: a clone without it is not converted.
The maintainer's answers on #1133: quarantined entries stay
skipped (not shown); a per-platform program is named by the registry id as is (`poolside`); an npx or uvx entry is "not installable
from the window" and its kind starts only on a signed start (`docs/specs/protocol.md`, "ACP registry kinds"), and a node's policy can
switch registry kinds off.

## Rung 3: `agora agent install` (binary-download only)
`agora agent install NAME --list FILE [--root-key HEX|FILE] [--go-back]` installs one agent program on the machine the owner is
typing at. Code: `crates/agora-adapters/src/agent_install.rs` (the logic, with the network and the signature tool behind traits) and
`crates/agora/src/agentcmd.rs` (the words and the question). Nothing here involves the hub, a window or a protocol message.

1. **The list.** Read from `--list`, opened with `verify_list` under the root key (`--root-key` as 64 hex characters or a file; default
   `<AGORA_HOME>/agent-list-root-key`). The newest accepted version is kept in `<AGORA_HOME>/agents/list-state.json` (`{"version":N}`,
   replaced only by a rename so a crash leaves the old file whole, only goes up), so an older list is refused as a rollback
   (`agent.install.index_invalid`, detail `rollback`). The version is recorded under the install lock after the record is read
   again there: a list checked against an older record is refused as `rollback` when another install recorded a newer list
   meanwhile, and the same version is already recorded. The check fails closed (#923): only a missing file means "no list accepted
   yet" (the list is accepted and its version recorded). The file is opened without following a link at its last path component
   (`list-state.json` itself) and checked on the opened handle. Recording a version opens the `agents` folder once (a link or
   junction there is refused) and does everything else through that held handle (`agora_platform::ConfinedDir`, #1000): the first
   read, the install lock (`agents/.lock`), the read again under it, and the replace (a new private file beside the record, renamed
   over it), so all of them address the same folder even if another folder is put at its path meanwhile. Not covered: the folder is
   opened by path that one time (a link checked and then opened, as in item 7), the check before an install
   (`last_seen_version`) is one read by path, the removal of `.lock.stale-*` names left by older versions goes by path, and on
   Windows the lock file is opened at the held folder's present path and then refused when it is not inside the held folder (an
   empty file may be left in a folder put there) and a replace fails while another process has the record open. A file that is there but cannot be read or understood (no permission, a folder or link at that path, larger than
   4 KiB, not a JSON object with exactly one whole-number `version`) refuses **every** list, older or newer, with
   `agent.install.index_invalid`, detail `list_state_unreadable`, and is never overwritten. The owner recovers by removing the file
   and running the install again with the newest list from its publisher, which is then accepted as the first one; the message says
   so and names the file. Removing it is the owner's own decision on their own machine, the same trust as writing it.
2. **The plan.** `AgentList::offer` (a revoked publisher: `agent.install.revoked`), the entry's `binary-download` installer, and the
   key of this system (`agora_platform::platform_key()`: `linux-x86_64`, `darwin-aarch64`, `windows-x86_64`, `-musl` on a musl
   build); none: `agent.install.unsupported_platform`. The node prints the exact action from its own state: name, version, URL,
   SHA-256, publisher and key, signature key if any, the target folder, and the version check it will run.
3. **The approval is typed.** The owner types the agent name, exactly, on a terminal. There is no `--yes`; a stdin that is not a
   terminal refuses (`agent.install.not_approved`). Going to a version lower than the installed one (ADR-0087 item 9) is refused
   (`agent.install.downgrade`) unless `--go-back` is given and the owner also types the version.
4. **The download.** The address is `https://` with a DNS name, checked again (port 1 to 65535, no userinfo, no IP literal). The host
   is resolved by Agora first; one address that is loopback, private, link-local, unique-local, CGNAT (`100.64/10`), unspecified,
   multicast, documentation, benchmarking or reserved refuses the name, and IPv6 forms that carry an IPv4 address (mapped, NAT64,
   6to4, compatible) are judged by the address inside. `curl` is told to connect only to the checked address (`--resolve`), to ignore
   `.curlrc` and proxies, to speak only https, and to follow **no redirect** (a 3xx fails with `download_failed`); the body is read
   by Agora through a pipe, capped at 200 MiB, and hashed on the way (`agent.install.download_failed`, detail `too_large`).
   `curl` missing is `agent.install.tool_missing`.
5. **The checks.** SHA-256 equals the entry's (`checksum_mismatch`). With `signature_url` and `signature_key`, the detached signature is
   fetched the same way (64 KiB cap) and checked with `ssh-keygen -Y verify -I agora-agent -n file` against
   `<AGORA_HOME>/agent-keys/<signature_key>.pub` (an allowed-signers file naming the principal `agora-agent`); no such file refuses
   before any download (`signature_invalid`, detail `key_missing`).
6. **Format.** The download is the program, named by the entry's single `provides` name (`.exe` added on Windows), or, for an
   entry with `cmd`, a `.tar.gz` (its URL's path ends in `.tar.gz` or `.tgz`) holding it at `cmd`. After the hash and the signature,
   which cover the archive as downloaded, only that one entry is written, as a plain file (`crates/agora-adapters/src/archive.rs`,
   flate2 and tar, decided 2026-11-30): nothing else of the archive is created. The whole archive is refused
   (`agent.install.unsupported_format`, with the detail) when any entry's path is absolute or has `..` (`archive_unsafe_path`), when
   any link leads out of it (`archive_unsafe_path`), when the program is a link, a folder or a special file (`archive_not_a_file`),
   appears twice (`archive_duplicate`), is missing (`archive_program_missing`) or larger than the reader's bound
   (`archive_too_large`), when more than 100 000 entries or 800 MiB of inflated bytes would be walked (`archive_too_much`), and when
   it is not a gzip-compressed tar (`archive_unreadable`). A `.` folder, in the archive's names or in `cmd`
   (`./name`), is no name; what a person signs holds `cmd` as the list spells it. For an `archive-tree` entry
   (ADR-0142 Amendment C) the same pass writes every listed file under `root` (`archive::extract_tree`): every whole-archive check
   above holds, a device, FIFO or other special entry anywhere refuses it (`archive_not_a_file`), every entry under `root` but a
   folder must be listed (`archive_unlisted`: what a vendor adds after the review stops the install), and a listed file must be a
   plain file (`archive_not_a_file`; so the entrypoint is never a link), appear once (`archive_duplicate`), be present
   (`archive_program_missing`, with its index), stay within the bound (`archive_too_large`) and ask for no setuid or setgid
   (`archive_unsafe_mode`; the mode written comes from the list's `exec` alone). An entry named only `./` is `archive_unsafe_path`.
   A tree is written only after the hash and the signature, and only when the disk holds four times the download
   (`agent.install.disk_full`, detail `room`): into the staging folder through the held handles (each folder made without following
   a link and kept to its owner, each file new), a program written aside and made in place by a child process as one program is
   (F2451), its bytes checked again, `0700` for a listed `exec` and `0600` otherwise. The version folder then holds the files at their
   paths, `.agora-origin` (its last line the entrypoint's SHA-256) and `.agora-entrypoint` (the entrypoint's relative path). The
   verify runs the entrypoint by its full path in the new folder; the launcher in `agents/bin` resolves to it (a copy on Windows,
   which the node never starts: its lookup returns the folder's own entrypoint). A tree has no go-back yet (`kept_versions` is empty
   for it). `agora agent install` lists every file before the name is typed. `cmd` with a `.zip` is
   refused with the detail `zip` (its reader is a later step, for Windows), and with any other download with `archive`.
7. **Layout.** `<AGORA_HOME>/agents/<name>/<version>/<exe>` (folders `0700`, program `0700` on Unix; a protected ACL on Windows),
   `<AGORA_HOME>/agents/<name>/current` (the installed version), and the launcher `<AGORA_HOME>/agents/bin/<exe>`: a relative symbolic
   link on Unix, a copy on Windows; `<name>/exe` records which launcher name an agent owns (another agent is refused that name, and
   an agent cannot be named `bin`). The `agents` folder itself must not be a link or junction (refused); it is opened once and the
   temporary folder, the staged program, the signature file and the version-folder checks go through `agora_platform::ConfinedDir`
   (a link is refused, never followed), as do the install lock and `list-state.json` (item 1). The later steps (the rename into
   place, the launcher, `current`, the removal of old versions) use ordinary paths inside that private folder, under the install
   lock; they are not handle-relative.
   The folder is made in `.tmp-<pid>` and renamed into place; nothing in `bin` changes until `verify` passed.
8. **Verify, then switch.** The new program is run with the entry's `verify` arguments, 10 seconds, stdin closed, an empty environment
   but `PATH=/usr/bin:/bin` (system folders on Windows) and a throwaway home and working folder beside the stage, removed when it ends
   (no token or secret of Agora reaches it, and nothing it writes for itself stays in the version folder, which holds only the checked
   files and the records); the
   first 4096 bytes of its output (standard output then standard error) must match the entry's regex and it must exit with success,
   and the `provides` program must exist (`verify_failed`, `timeout`). Only then the launcher moves (atomic rename) and `current` is
   written; if either step fails the previous launcher is put back first. A failed verify removes the new folder and leaves the old
   launcher. A folder the launcher resolves into is never removed. The new version and the one before it are kept; older
   ones are removed. Where the launcher is a copy (Windows), the new one is made and checked under another name, then the old one is
   renamed to `<exe>.before-<n>` in `bin`, which works while it runs, and the new one takes its name; the old one is renamed back on
   any failure. It is removed once `current` is written, or, while it still
   runs, by a later install or node start. Which version a copy stands for is told by its size and bytes. When neither record can be
   read and no version folder holds those bytes, a version folder that is already there is not replaced (`in_use`).
9. **One at a time, and crashes.** `<AGORA_HOME>/agents/.lock` is held with the system's file lock (`File::try_lock`; opened through
   the held `agents` folder with `ConfinedDir::open_lock`, the checks of `agora_platform::open_lock_private`), which the system releases when its owner ends, so a crash never leaves it held and nothing
   is taken over (audit F100: the earlier rename-and-check takeover let two installs hold it at once). A lock held by another install
   is `agent.install.in_progress` after a wait of at most one second (a process another thread is starting holds a copy of the
   handle until its exec). While held, the file holds `pid start boot` of its owner (a reused pid does not look alive) for older
   versions, which judge the lock by that text alone; a live owner named there (an older version holding it) is also
   `agent.install.in_progress`, and empty or unreadable text never blocks. On release the file is emptied, never removed. On
   Windows the file is opened without delete sharing, so while any process has it open it can be neither renamed nor removed. Limits
   while versions are mixed: an older version answers `agent.install.in_progress` at once for 60 seconds after a newer one released
   the lock (it reads the young empty file as somebody still writing); on Windows an older version cannot read a held lock (the
   system lock is mandatory there) and judges it by its age, so after 60 seconds it tries to take it over, but its rename fails while
   the newer one holds the file open and it answers `agent.install.in_progress`; elsewhere it reads the owner text. An older version
   taking a fresh lock in the instant a newer one also does is not excluded (on Linux and macOS it can move the file a newer one has
   just opened). An older version that ended between putting a lock back and removing the name it had moved it to leaves `.lock`
   with a second name, which the private open refuses: the `.lock.stale-*` names are then removed and the open is tried once more.
   A home on a network file system gets what that system's locks give: on Linux NFS a file lock is per process (two installs in one
   process would not exclude each other; each `agora agent install` is its own process) and needs the server's lock service; on
   macOS a file system without these locks makes every install fail with `agent.install.io_failed`. The list version is remembered
   under the same lock. Every run first removes `.tmp-*` folders, `.lock.stale-*` files older versions left and half-made launchers
   a crash left, and puts back a launcher a crash left set aside (`<exe>.before-<n>`) unless the switch had been recorded; a node's
   start does this last part too, but only when no install holds the lock.
10. **Never** a script from the entry, `sudo`, a shell profile edit, or a write outside `<AGORA_HOME>`.

Test seams: `Tools` carries the resolver, the fetcher and the signature checker; the command line always passes the strict ones
(`SystemResolver`, `CurlFetcher`, `SshKeygen`). The address rules run on the answers of whatever resolver is passed.

## Used by the node and shown by doctor (ADR-0087 items 3 and 6)
A program `agora agent install` put under `<AGORA_HOME>/agents/bin/` is the one the node starts for a kind whose manifest `launch`
(terminal agents) names it, and `agora doctor` reports it as installed "by Agora" with its version, against "by you" for a program found
only through the user's `PATH` or a full path. The lookup (`agent_install::installed_program`) happens before the user's `PATH` and
accepts a program only when all of these hold; otherwise the `PATH` decides as before:
- the manifest's program is a plain file name (no separator, not `.` or `..`); on Windows `claude` also matches the installer's `claude.exe`;
- an agent folder's `exe` file names it, and that agent's `current` file names a version;
- `agents`, `agents/bin` and (Unix) the version folder are real folders (not links, not junctions), this user's, and not writable by group or others;
- the launcher is what the installer writes: on Unix a link that resolves to `agents/<name>/<current version>/<program>`, on Windows a
  regular file in `bin`; a link to anywhere else (another agent, an old version, outside `agents`) is refused;
- on Unix the resolved file belongs to this user and is not writable by group or others.
When a folder owns the name but a check fails, the node writes a line to its log (the program's file name only) and starts the one on the `PATH`; `agora doctor` adds an "installed by Agora, but not safe" note (`agent-unsafe`).
The node then starts the resolved real file by its full path. The agent's own `PATH` is not changed: it does not gain
`agents/bin`, so an agent that needs a sibling program installed the same way will not find it there. Agents started through ACP or an
adapter command still resolve their program through the user's `PATH`.

## Not here
No `.zip` (a later step, for Windows), no other installer kind (`npm-global`, `package-manager` and `vendor-script` are rung 6), no signed
device approval, schema message, hub involvement or window (rungs 4 and 5), no `agora agent source add`, no refresh of the list. The
node does not put `agents/bin` on an agent's `PATH`, and ACP and adapter commands are not looked up in `agents/bin` yet.
