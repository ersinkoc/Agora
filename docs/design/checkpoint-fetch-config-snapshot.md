# The checkpoint fetch in a node-owned git directory: closing the config window (design)

Status: built (t-4618). Design proposed by gmktec/agent-28 for agent-191 on 2026-12-08.

## The problem left

The checkpoint fetch (ADR-0156 slice 3, `crates/agora-node/src/git/checkpoint_fetch.rs`) is network git that the node runs. The node is
not confined, and the fetch runs in a checkout an agent can write. The node reads the checkout's config and refuses the fetch when a key
that runs a program or changes how git connects is set. Then it starts git, which reads the config again. A key that an agent writes
between those two reads is not seen.

t-3596 and its follow-up closed that window key by key:
- The ssh command comes from `GIT_SSH_COMMAND`.
- The credential helpers are reset through `GIT_CONFIG_COUNT`.
- `core.alternateRefsCommand` and `fetch.bundleURI` are set empty.
- The upload program and the refmap are named on the command line.
- The fetch goes through a remote of its own with a random name and its own `insteadOf`, so no `remote.<url>.*` key or `insteadOf` rule
  of the checkout applies.

What is still open is `http.*`. A key there can, for example:
- turn TLS verification off (`sslVerify`), or root it in another CA (`sslCAInfo`, `sslCAPath`);
- send the connection to another address (`curloptResolve`, `proxy`, `proxySSL*`);
- hand on the person's Kerberos ticket (`delegation`);
- make the node write a cookie jar over any file it can write (`cookieFile` plus `saveCookies`).

These keys could be overridden one at a time, with an `http.<the fetch's URL>.<key>` on the command line: the most specific URL wins,
and the command line is read last. That does not close the class:
- `proxy`, `sslCAInfo` and `sslCAPath` have no value that means "unset". An empty proxy turns off the person's environment proxy, and
  the default CA bundle has no portable path.
- Every new `http.*` key that git adds would need its own guess.

## The idea: check a copy, and run git on the copy

The window exists because the node checks one read of `.git/config` and git does a second read. Instead:
1. The node reads the checkout's own config once, up to 1 MiB per file. It reads `config` and also `config.worktree` when
   `extensions.worktreeConfig` is on.
2. It checks those bytes with `git config --file <copy>`, against the same rules as today.
3. It writes a bare repository config from the checked repository and object format fields, then runs the fetch with that
   `GIT_DIR`.

git never reads the checkout's live config for the fetch, so anything an agent writes after step 1 does not exist for it.

The node's git directory, under the node's data directory, once per fetch:
- `config`: a bare repository config with the checked repository version and object formats. The node checks both local and
  enabled worktree config with includes disabled, and refuses either file if it declares an include.
- `HEAD`: a fixed `ref: refs/heads/agora-none`. The fetch does not need the checkout's HEAD.
- `objects/info/alternates`: the checkout's common object directory. Git can also follow that directory's live alternates.
  The checkout pin rechecks the trusted alternates baseline when one is registered.
- `packed-refs`: up to 65,536 checkout ref tips from the hardened `for-each-ref`. This helps Git negotiate which objects are
  already available. If the file exceeds 16 MiB, the fetch proceeds without the tips. It works with source refs stored as files
  or reftable.
- `shallow`: a copy of the checkout's, when it has one.
- An empty `hooks` directory, and no `info/`.

The fetch writes its pack into the node's directory and its ref into the node's `refs/agora/checkpoint/...`. After that, two more
steps follow, and neither touches the network:
- The node copies the pack and its index through a held handle to the checkout's `objects/pack`. It publishes the pack first
  and then its index, with a temporary file and atomic rename for each. The checkout pin and shallow boundary are checked
  before publication.
- The node reads the fetched object names in one pass and writes only the checkpoint refs itself (`git/private_ref.rs`, t-5325),
  never through git's ref backend, which appends to a reflog that already exists at the ref's name whatever
  `core.logAllRefUpdates` says. Each ref's folders are opened from the held shared Git folder without following a link (made when
  missing); `<ref>.lock` is created exclusively, as git does; the object name is written, synced and renamed over the ref, and the
  folder is synced. Nothing under `logs/` is opened, so a link planted there at any moment is never written through. The writes go
  one at a time, the `commit-<n>` names first and `branch` last, so a failure midway never leaves the branch without the refs
  before it; the fetch fails unless every write succeeded. A checkout whose refs are in reftable (`extensions.refStorage`) is
  refused before the fetch. A lock left by a crashed writer blocks that ref, as it does for git: the write waits 2 s (never past
  the fetch's deadline), then is refused, the transfer answers `task.checkpoint_ref_locked` with the lock's path, and the person
  removes the lock; the node never removes a lock it did not make. On Windows a rename over a ref another process holds open is
  retried for 2 s (never past the deadline).
- The node removes a checkpoint's private refs (`git/private_ref.rs` `remove_folder`, t-5325) when a later look finds the checkout
  holds the checkpoint without them, and at node start for those not written for 14 days. Never by `update-ref -d`, which unlinks the
  ref's log by path, so a folder link planted at the log's place would delete a file elsewhere (git 2.53 does: the red test shows it).
  It removes the loose refs and the log folder of the same name through held folders, every entry checked first: a link, a folder or
  anything that is not a plain file anywhere on the way or in either folder refuses the whole removal, and a `.lock` there (a writer at
  work) keeps it. The off-thread startup sweep also counts packed checkpoint entries for a log message. It reads
  at most 16 MiB plus one byte through the held common Git folder. A missing, oversized or unreadable file
  never blocks loose cleanup. Git records no per-ref age there, and a loose ref can hide a packed one. The
  node leaves `packed-refs` unchanged. The [board manual](../manual/board.md) explains how to check retained
  references and remove one by name and expected object ID. The loose-ref test plants a folder link at `logs/refs/agora/checkpoint/<hex>`
  over a canary that survives.

Then `checkpoint_reach_at` looks as it does now, and the node's directory is deleted. Node startup removes checkpoint directories
left by an interrupted run after acquiring the node data lock.

## What it costs

- **Disk:** fetched pack data exists in the private directory and the checkout while publication is in progress.
- **Time:** one `for-each-ref` seeds negotiation before the fetch. One `for-each-ref` and one small file write per ref publish the refs
  afterward, with the pack and its index copied under the fetch's existing deadline (3 s, 10 s on Windows).
- **Code:** a module of about 200 lines plus tests, in place of the per-key overrides. These parts of the fetch stay as they are:
  `GIT_ALLOW_PROTOCOL`, `GIT_SSH_COMMAND`, the credential reset, the fetch's own remote and the command-line flags. They cost nothing,
  and they still matter, because git still reads the person's system and global config.

## Risks and what has to be measured first

- **Repository extensions:** the private config carries the checked object-format settings:
  - `objectFormat` and `compatObjectFormat` (sha256);
  - `refStorage`, which does not matter here, because the node's directory uses files;
  - `partialClone` and the promisor remote. A partial clone would lazily fetch a missing object through the checkout's promisor
    remote, which is network git under the copied config.

  The fetch already says `--no-auto-maintenance`. The first implementation will refuse a checkout that declares a partial clone
  or a promisor remote. Clearing `extensions.partialClone` leaves the promisor setting in place in both measured versions.
- **Shallow checkouts:** the copied `shallow` file has to match the checkout's at the moment the pack goes in. A checkout deepened or
  unshallowed in between gets a pack for the old boundary. That still adds only objects, never removes any, so the worst case is an
  extra download.
- **Copying the pack:** the checkout's `objects/pack` is a folder an agent can write. A link swapped in there is the same race the node's
  other writes face, and they use `with_links` and the pin checks around the copy. On Windows the copy needs no symbolic links, because
  alternates are a text file.
- **The negotiation's haves:** these are only the ref tips the node read. A ref that an agent adds later is not offered, which costs
  bandwidth only.
- **The person's own settings:** the network Git process still loads system and global config. A global `includeIf.gitdir`
  condition is evaluated against the private Git directory. SSH, credential helpers and URL rewrites continue to be selected
  from the person's settings against the checkout before the fetch.
- **What stays open:** keys in the person's global config are trusted by design. The remote's URL is still the checkout's to name, which
  is why the policy is off by default (the threat model, T119).

### Checkout compatibility measured on Linux

The fixture used a local file remote, an eight-commit history, and one new checkpoint. Every trial started with a fresh node-side
Git directory. It wrote the checkout's ref tips into `packed-refs` and used its objects as an alternate. The shallow checkout used
depth two and the scratch directory got a copy of its boundary file. The partial clone was made with `--filter=blob:none --no-checkout`.
The 2.31.0 build exercises the minimum version for the fetch's `GIT_CONFIG_COUNT` guard.

| Git | Checkout and fetch configuration | Successful trials | Median |
| --- | --- | ---: | ---: |
| 2.31.0 | Shallow with copied boundary | 12/12 | 39.05 ms |
| 2.31.0 | Partial, checkout config copied | 12/12 | 40.21 ms |
| 2.31.0 | Partial, `extensions.partialClone` cleared | 12/12 | 40.29 ms |
| 2.53.0 | Shallow with copied boundary | 12/12 | 53.26 ms |
| 2.53.0 | Partial, checkout config copied | 12/12 | 54.60 ms |
| 2.53.0 | Partial, `extensions.partialClone` cleared | 12/12 | 55.27 ms |

Both versions put `remote.origin.promisor=true` in the partial clone. These trials fetched the expected tip and observed no nested
fetch. They measured negotiation on these fixtures. The implementation retains shallow support and checks that the original
boundary still matches before publishing the pack.

## How it would be proved

Red first, as t-3596 was:
- For each `http.*` key named above, written in the window, show that the fetch uses it today.
- Each fix-side test writes that key in the window and asserts that it is not used:
  - a proxy: a listener that counts connections;
  - `curloptResolve`: a second server that must see nothing;
  - `extraHeader`: the server reads the headers;
  - `cookieFile`/`saveCookies`: no file is written.
- The existing window tests stay as they are.
- The first fetch from a partial clone and from a shallow checkout is measured before anything is decided for them.

## Validation

- The effective-config regression changes the checkout after the node prepares the snapshot and verifies that the fetch's
  Git command reads none of the checkout's HTTP options from its local config.
- The shallow regression fetches a real missing commit from a local fixture and checks the checkout's boundary bytes.
- The include and promisor regressions verify that the unsupported configuration is refused before a fetch.
- The planted-log regression (t-5325) hard-links the private ref's log name to a canary right before the refs are written, after
  every check: the canary is unchanged and the ref is written. Before t-5325 git appended a line to it. The private-ref writer's own
  tests cover a hard link at the ref, a folder link or junction on its way, a held lock, a packed entry and a reftable checkout.
- The existing t-3596 tests cover the transport's command, credential and ref restrictions.
