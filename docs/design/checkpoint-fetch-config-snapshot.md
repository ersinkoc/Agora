# The checkpoint fetch in a node-owned git directory: closing the config window (design)

Status: proposed (2026-12-08, gmktec/agent-28 for agent-191). Not built. The follow-ups item "The checkpoint fetch's check-then-fetch
window" points here.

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
1. The node reads the checkout's own config once, as bytes: `config`, and `config.worktree` when `extensions.worktreeConfig` is on.
2. It checks those bytes with `git config --file <copy>`, against the same rules as today.
3. It runs the fetch with a `GIT_DIR` of its own, whose `config` is exactly those bytes.

git never reads the checkout's live config for the fetch, so anything an agent writes after step 1 does not exist for it.

The node's git directory, under the node's data directory, once per fetch:
- `config`: the checked bytes, local and worktree concatenated. Refused when they hold an `include.*` or `includeIf.*` key, because an
  include names another file that an agent can write.
- `HEAD`: a fixed `ref: refs/heads/agora-none`. The fetch does not need the checkout's HEAD.
- `objects/info/alternates`: the checkout's object directory, and the alternates the node recorded for it
  (`trusted_alternates::Baseline`). git reads the checkout's objects through it, so the negotiation does not download what the
  checkout holds.
- `packed-refs`: the tips of the checkout's refs. The node reads them with its hardened `for-each-ref` and writes them as data, so
  the fetch's negotiation offers them as "haves". This works whatever the checkout's ref storage is (files or reftable).
- `shallow`: a copy of the checkout's, when it has one.
- An empty `hooks` directory, and no `info/`.

The fetch writes its pack into the node's directory and its ref into the node's `refs/agora/checkpoint/...`. After that, two more
steps follow, and neither touches the network:
- The pack goes into the checkout. The node copies the pack and its index into the checkout's `objects/pack`, with a temporary name and
  then a rename, as git does. This is a file copy by the node, not a second git fetch, so the checkout's config plays no part.
- The private ref is set with the node's hardened `update-ref`, which already runs in the checkout today.

Then `checkpoint_reach_at` looks as it does now, and the node's directory is deleted.

## What it costs

- **Disk:** one pack while the fetch runs, the size of what is missing. The copy into the checkout doubles that for a moment, and the
  node's copy is deleted at the end. The node writes no ref data beyond one `packed-refs` (one line per ref).
- **Time:** one `for-each-ref` and one small file write before the fetch, and one copy, one rename and one `update-ref` after it. These
  are milliseconds next to a network fetch. All of it stays inside the existing 3 s deadline.
- **Code:** a module of about 200 lines plus tests, in place of the per-key overrides. These parts of the fetch stay as they are:
  `GIT_ALLOW_PROTOCOL`, `GIT_SSH_COMMAND`, the credential reset, the fetch's own remote and the command-line flags. They cost nothing,
  and they still matter, because git still reads the person's system and global config.

## Risks and what has to be measured first

- **Repository extensions:** the copied config carries them unchanged. Several of them have to work against the alternates:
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
- **The person's own settings:** `http.*`, `url.*` and every other setting from the system and global config still apply, as today.
  Only the checkout's own scopes become a fixed copy.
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
