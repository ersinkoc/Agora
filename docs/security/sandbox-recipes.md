# Sandbox recipes

Lines for the node's `<data>/policy` that let real tools work under `sandbox = worktree` (ADR-0047). Every line widens what **every**
confined agent on that node may touch, so add only what you use. To confine some agents only, leave `sandbox = off` and add
`sandbox.kind.<kind> = worktree` (one kind, for example `sandbox.kind.codex = worktree`) or `sandbox.project.<project> = worktree`,
where `<project>` is the project's remote as the window shows it (`github.com/acme/app`, every checkout of it) or its full id with
the root (`github.com/acme/app#<root>`, that one only); these lines only raise the level (an agent gets the strictest of `sandbox`,
its project's lines and its kind's line). `agora doctor` lists them. Paths are absolute, or `~/` below the home folder (PR #244; before it,
write the full path). A path that does not exist is skipped; `agora doctor` names every policy path the node drops or cannot find yet.

What is never a default, and why: `~/.gitconfig` and `~/.config/git` can hold credentials (`url.*.insteadOf` with a token, credential
helper settings), so reading them is the owner's choice, not the node's.

## Git inside a confined agent

At each confined launch the node writes a small Git configuration to `<data>/git-config/` (normally
`<AGORA_HOME>/data/git-config/`). Git uses that file for its global settings, with `GIT_CONFIG_GLOBAL` pointing to it
and `GIT_CONFIG_NOSYSTEM=1`. The node grants read access to the one file for that launch. The grant allows opening the
file while keeping directory listing, sibling reads and writes denied. If the agent's ordinary grants reach that folder,
or the node cannot prepare the private file, the node skips the generated settings. Each file lasts as long as its launch:
the node removes it when the agent ends, is stopped or crashes (a restart writes a new one), and when a start fails after
the file was written. Files of launches a node never ended (it was killed, or the machine stopped) stay in that folder. See [ADR-0078][git-config] and
[ADR-0098][git-config-location].

The node copies these keys when set in your own global configuration: `user.name`, `user.email`, `init.defaultBranch`,
`core.autocrlf`, `core.ignorecase`, `core.filemode`, `pull.rebase`, `push.default`, `push.autoSetupRemote` and `color.ui`.
It reads them with `git config --global --no-includes`, so settings defined through `include` are left out. It skips
empty or long values and values with control characters. Keys other than the two identity keys also require values made
up of letters, digits, `_`, `-` and `.`. The node clears `GIT_CONFIG_COUNT` and `GIT_CONFIG_PARAMETERS` overrides
when it supplies the file. Other inherited variables such as `GIT_SSH_COMMAND` and `GIT_EXEC_PATH` are outside this setting.

Your global ignore and attributes files (`core.excludesFile` and `core.attributesFile`, by default `~/.config/git/ignore` and
`~/.config/git/attributes`) are copied beside that file for each launch, up to 1 MiB each, so your ignore rules keep working while the
agent cannot read your home folder. The agent can read those copies: if your configuration names some other file there, up to 1 MiB of
it reaches the agent, so point those two settings only at ignore and attributes files. A FIFO or anything but a regular file is copied as
empty.

If you list `~/.gitconfig` in `sandbox.read`, the agent uses your configuration as before, including settings such as
`safe.directory` for a checkout owned by another user. The node leaves generated files on disk after each launch and
retains copies in legacy locations for agents still using them. `agora doctor` warns when it cannot find a
`user.name` or `user.email` to copy on a machine that confines agents.

[git-config]: ../adr/0078-a-confined-agent-gets-a-git-configuration-the-node-wrote.md
[git-config-location]: ../adr/0098-generated-git-configuration-belongs-to-the-node.md

## ACP registry agents that start through `npx` or `uvx` (#1150)

Such an agent's package runner starts in a folder of its own for each start, `<data>/runner/<agent id>.<random>`, not in the
project. A confined agent gets a write grant to that folder, as to its worktree (on macOS it is opened again below the node's closed
home); nothing else of the data folder. To run confined, `npx` and `uvx` will usually also need their caches and your own configuration (`~/.npm`, `~/.npmrc`,
`~/.cache/uv`, `~/.config/uv`) in `sandbox.read` or `sandbox.write`. See `threat-model.md`, T52.

## Signals (G017)

A confined agent can't signal processes it didn't start. On Linux with Landlock scopes (ABI 6, Linux 6.12) it signals only what it
started itself (and what those started): not the node, the holder, another agent or your shell. A `kill` aimed at anything else fails
with `EPERM`, and so does `kill -0` on a process outside the agent's domain (a tool that checks whether a process lives that way sees
"not permitted", which most read as "it exists"). So an agent can't stop a dev server you or another agent started; stop it yourself, or
let that agent start it. Signals to the agent (from the node, the holder, its terminal's Ctrl+C) are not affected. On an older kernel
signals are not limited. On macOS the same holds: a confined agent signals only processes of its own sandbox (itself and what it
started); another agent is a sandbox of its own even with the same policy. On Windows a confined agent cannot end, suspend or reach
into a process it didn't start (the node, the holder, another agent, your shell and your other programs), nor send it Ctrl+Break, and
it ends its own children (t-817, measured 2026-12-03). Windows confinement is off by default.

## Restarts and updates (`sandbox.hold`)

A confined agent keeps running when the local service restarts or updates, as an unconfined one does: the machine's agent keeper
starts it with the local service's own confinement, and the next local service takes it up still confined (ADR-0160 Amendment A).
This is the default on Linux (terminal agents and chat agents) and on macOS (terminal agents; a confined chat agent there still
stops and comes back as your Resume setting says). On Windows every confined agent stops and comes back that way.

- **To go back,** add `sandbox.hold = off` to this machine's policy and restart the local service. Confined agents then start in the
  local service and stop with it, as before. Any value but `on` or `off` also counts as off, and `agora doctor` lists it as a line it
  did not understand.
- **A kept agent keeps the confinement it started with.** A narrower policy, or a fix to the confinement in an update, reaches it at
  its next start: restart the agent to apply it.
- **An older keeper.** A keeper started by Agora before this (link version below 7) cannot start confined agents. Until it is
  replaced, they start in the local service and stop with it, and `agora doctor` says so. When you can stop its agents, run
  `agora down --agents`, then `agora`.

## Terminals and device files (G014)

A confined agent may use its own terminal (also by name: `/dev/stdout`, `/dev/stderr`, `/dev/tty`) and the device files every program
needs (`/dev/null`, `zero`, `full`, `random`, `urandom`, `ptmx` and `/dev/shm`), and no other terminal of yours: it cannot read what you
type in another terminal (another agent's, or your own shell) or write into one. A program that makes a terminal of its own (`tmux`,
`script`, `expect`, a shell tool that runs commands in a terminal it opens) therefore fails in a confined agent. The one owner opt-in, on
Linux and macOS alike, is `sandbox.write = /dev/pts` ("confined agents may open terminals"). Where confined agents get namespaces of their
own (Linux, below) it gives each such agent a terminal space of its own: new terminals from its own `devpts` instance, its own terminal
still named, and no other terminal of the user. Elsewhere it **reopens every terminal of the user** to every confined agent of the
machine, to read and to write, and `agora doctor` names it. Keep it off there unless an agent you trust must have it. In its own terminal
space a program that opens a new terminal's other end by its name (`posix_openpt`, `ptsname`, then `open`) is refused; `openpty` and
`forkpty` (tmux, `script`, Python, node-pty) work.
Other ways to another terminal stay closed on Linux: its name (`/dev/pts/N`), `/proc/<pid>/fd/<n>` of the process that holds it (Landlock
keeps a confined process out of processes outside its domain), and `/dev/ptmx`, which only makes a new pair of the agent's own.

On Linux `/dev/shm` (POSIX shared memory) is open to every confined agent, because Chromium (Playwright), Python's `multiprocessing`
and others fail without it, and its names are flat (`/dev/shm/<name>`), so no folder of its own can be given to one agent. Where the
system allows it, each confined agent therefore starts in a user and mount namespace of its own (ADR-0151): a `/dev/shm` no other agent
and not the machine sees, no capability at all, and no way to mount anything. `agora doctor` says whether it applies and why not. Debian,
Fedora and Arch allow it by default. Ubuntu 24.04 and later allow it only to a program an AppArmor profile names, so there it takes one
root step, for a root-owned install only (a program you own could be replaced by any process of yours, which would then get user
namespaces):

```sh
sudo install -o root -g root -m 0755 "$(command -v agora)" /usr/local/bin/agora
sudo /usr/local/bin/agora confinement enable-namespaces    # `disable-namespaces` removes it
```

then make the node run that program (for the login service, `/usr/local/bin/agora service install`) and restart it. A root-owned
program is replaced by an update only with root's rights too; after one moves it, run the step again. `agora doctor` says when (it holds the profile against the program the running local service
runs, or its own when none runs), and so do the last line of `agora update` and the node's
log at its start (`confined-namespaces-profile-moved`), each with the command: the step again for a root-owned program, or for a
program you own, a root-owned copy put at the path the profile names (`sudo install -o root -g root -m 0755 <program> <that path>`),
which the node must then run. When the login services already run that root-owned copy and `agora update` replaced your own, it ends
with just two lines: the install to run as administrator, then the command that restarts those services (only the restart once that
copy is already the new version). It also leaves that install in `<home>/update/root-step.json`, so the machine's card and Machines
in the owner's window say "One step left on <machine>" with the command to copy, from the services' next start until they run the new
version (ADR-0151 Amendment A); the window only shows it, and only as that one install over `/usr/libexec/agora-step/agora`: a root copy
put elsewhere gets the two lines from `agora update` but no window notice. Where namespaces do
not apply, the confined agents of one user **share** `/dev/shm`: one can read or replace another's shared-memory objects, and `agora
doctor` says so; run agents that must not see each other as different OS users.

On macOS the device files are the same set (with `dtracehelper`, `/dev/std*` and `/dev/fd`; no `full` or `shm`), and the agent's own terminal
stays open by its name (`/dev/ttysNNN`). Every other terminal device is closed by name, to reads and writes. Seatbelt cannot tell a terminal
the agent made from another, so there `/dev/ptmx` alone does not make a usable pair: `script`, `tmux` and the like fail confined unless the
owner writes the same `sandbox.write = /dev/pts` (macOS has no such folder; the line is the opt-in), which leaves every terminal open. Serial
ports (`/dev/tty.*`, `/dev/cu.*`: Bluetooth, USB adapters, the debug console) are closed to a confined agent on macOS, with or without
that line.

## Unix sockets, the ssh-agent and `git push` over ssh (ADR-0083)

A confined agent does not get `SSH_AUTH_SOCK`, `GPG_AGENT_INFO`, `DBUS_SESSION_BUS_ADDRESS`, `DOCKER_HOST`, `TMUX` or `TMUX_PANE` from the
node, on every system. Where the system can refuse the connection, it also refuses unix sockets the agent was not given: on Linux before 7.1 (Landlock ABI 6 to 8) only abstract
sockets, so an agent that goes looking can still find an ssh-agent or docker socket in a file path there. From Linux 7.1 (Landlock ABI 9) it refuses
both, except the sockets given to the agent and those its own processes make. **On macOS that second layer refuses every unix
socket outside the agent's allow-list** (its mesh socket, worktree, private temp folder, `/private/var/run/mDNSResponder` and your `sandbox.sockets`). A macOS developer measured
on a real Mac (macOS 27.2.1, 2026-11-17) that the agent's own socket connects, another one is refused and the name resolver works; a confined `git commit` runs. **Not measured yet** with real agents:
the other system sockets a tool may need (DNS in every tool, `git` over https, `cargo`, `npm`, Claude Code, Codex under `worktree`); a tool that needs one the list does not name fails, and you add it with `sandbox.sockets`. `agora doctor` says which of these this machine does, and which variables the node scrubs and which you
pass.

**On Windows** (with its confinement switched on, ADR-0050) the confinement itself is the rule (ADR-0083 Amendment A, measured on
2026-12-01): a confined agent reaches its own mesh pipe and the sockets in its worktree and temp folder, and is refused your named pipes
(Docker Desktop's `\\.\pipe\docker_engine` among them) and AF_UNIX sockets outside its folders. An AF_UNIX socket file you list in
`sandbox.sockets` is opened to each confined agent while it runs, and closed again when it ends; it must exist when the agent starts. A
named pipe cannot be listed (it would change another program's own permissions): `agora doctor` names one you listed and ignores it. TCP to
`localhost` is not restricted.

**`git` over ssh (`git@host:...`, `ssh://`) does not work in a confined agent**: it reached the keys only through the ssh-agent, and a
confined agent cannot read `~/.ssh`. Push from your own checkout, or use an https remote with a credential you give that agent on purpose.
If you accept that the agent can then sign with every key in your ssh-agent, the steps are:

1. In the node's policy file add `sandbox.pass_env = SSH_AUTH_SOCK` (names only; one that is not a plain name, for example `SSH_AUTH_SOCK=/x`
   or `SSH_*`, makes the whole list empty).
2. On Linux before 7.1 nothing more is needed (the socket rule is not enforced for file-path sockets there). On Linux 7.1 or newer list the socket itself in `sandbox.sockets` (the value of `SSH_AUTH_SOCK` in your own shell). On macOS the socket itself has to be listed: `sandbox.sockets = /private/tmp/com.apple.launchd.XXXX/Listeners` (the value of `SSH_AUTH_SOCK` in your own shell). On Windows the OpenSSH agent is a named pipe, which cannot be given to a confined agent.
3. Restart the node (`agora node run`): the policy is read only at start. `agora doctor` then lists `SSH_AUTH_SOCK` as passed.

`sandbox.sockets` entries are absolute or `~/` paths (a relative path is dropped); one below the node's own folders, also through a symbolic link, is ignored. A socket
listed there is reachable by every confined agent on that node. Agents of the ACP kinds reach their client through pipes, and the mesh
bridge (`agora mesh stdio`) reaches the agent's own mesh socket, which is always allowed; neither needs a line here. An agent hosted by an
adapter (the ACP kinds) never inherits these variables and `sandbox.pass_env` does not change that. A dev server or a tool of
yours that talks to a unix socket outside its worktree or temp folder will need that socket listed in `sandbox.sockets` on macOS, Windows and Linux 7.1 or newer. On Linux the socket must exist when the
agent starts, and if its service restarts the agent reaches it again only after a restart of its own.

A job a confined agent hands to the node is confined on its own. On Linux 7.1 or newer it therefore does not reach a server the agent
itself started in `/tmp`. Let that server make its socket in the worktree, or in a folder that is there when both start and is listed in
`sandbox.sockets`. The helpers that WrongStack's processes share through sockets in `/tmp` were not tried under this rule.

## A confined agent's login (ADR-0084)

On macOS a confined Claude Code says "Not logged in": its subscription login is in the login Keychain (`~/Library/Keychains`), and the sandbox
rightly does not open that folder, which holds every password you have. The Keychain is not used here at all. Give the agent a token made for
it instead, kept by the node (a file in the node's private data folder, never sent to the hub), on any system:

1. Make a token for the agent. For Claude Code: run `claude setup-token` (needs a subscription; long-lived), or use an API key
   (billed per use, not against a subscription). For Codex: an API key. Make it for this purpose, so you can revoke it on its own.
2. On that machine: `agora node secret set CLAUDE_CODE_OAUTH_TOKEN` (or `ANTHROPIC_API_KEY`, `OPENAI_API_KEY`). Paste the value at the
   prompt (nothing is shown) or pipe it in; never put it in the command line. `agora node secret list` shows names only.
3. In the node's policy file add one line per kind: `credentials.claude-code = CLAUDE_CODE_OAUTH_TOKEN` (or `credentials.codex = OPENAI_API_KEY`),
   then restart the node (the policy is read when the node starts). `agora doctor` says what the node would give each kind, by name.

A token already in the node's own environment (a service environment) is used when no stored secret has that name, but only for a kind whose
policy line lists it. **This changed with ADR-0084:** a credential variable in the node's environment no longer reaches every agent: the
names Claude Code and Codex read are removed from every agent that is not listed for them. If you relied on that, add the policy line.

Three limits of the protection around the store itself. (a) With `sandbox = off` an agent is not confined and can read `<data>/secrets` like any
file of yours; the store protects nothing from an unconfined agent. (b) The node refuses to start a confined agent whose read or write grants
reach the secrets folder (`agent.sandbox_unavailable`, reason `secrets_reachable`), but only **at start** and only once a secret is stored, or while
the folder cannot be read
(on Linux a grant that reaches the data folder is refused whether or not a secret is stored, reason `protected_path_reachable`, #1114):
a secret you add while an agent with a broad grant (a read grant on your whole data folder or above) is already running is not caught, so
restart such agents after storing a secret. (c) Names Windows cannot use as file names (`CON`, `NUL`, `COM1`, ...) and a name that differs from
a stored one only in capitals are refused as secret names on every system.

What this cannot do: it gives the agent a token, not your login. A confined agent can send the token anywhere (the `worktree` level has no
network rules), can print it into its terminal, and a process of the same user may read another process's environment (`/proc/<pid>/environ`
on Linux, `ps eww` on macOS: not measured). On Linux with user namespaces the user's unconfined programs can also read a confined agent's
memory: the user owns the agent's namespace, which undoes Yama's protection (measured, t-5130; without namespaces the same open is
refused, and a confined agent never reads theirs). Closing it would need an ADR: another owner for the namespace, or
`PR_SET_DUMPABLE=0` in the agent. Interactive login inside a confined agent does not persist (the Keychain write is denied, which
is the point). Two logins of one kind on one machine are not solved by this.

## macOS (Seatbelt)

Checked on macOS 27.2 with a real node and a probe agent: `git status`/`commit`/`branch`, `cargo new` + `cargo build` + run, `npm init`,
`cc`, `xcrun`, `mktemp` all work, and writing `~/Documents` or reading `~/Desktop` is still refused.

```
sandbox = worktree
# git: the global config (git stops on an unreadable one)
sandbox.read = ~/.gitconfig, ~/.config/git, ~/.rustup, ~/.cargo, ~/.nvm
# cc, xcrun and plain mktemp use the per-user temp and cache folders whatever TMPDIR says;
# replace with the output of `getconf DARWIN_USER_TEMP_DIR` and `getconf DARWIN_USER_CACHE_DIR`
sandbox.write = /var/folders/xx/yyyy/T, /var/folders/xx/yyyy/C, ~/.cargo/registry, ~/.npm
```

- Rust through rustup: `~/.rustup` and `~/.cargo` (read), `~/.cargo/registry` (write) for downloads. With `cargo --offline` and a
  vendored tree the write line can go.
- Node: the folder Node is installed in (`~/.nvm` above; Homebrew's `/opt/homebrew` is readable already) and `~/.npm` (write, cache).
- Claude Code (installed with npm under `~/.nvm`): `sandbox.read` the Node folder, `sandbox.write = ~/.claude, ~/.claude.json`. It saves
  `~/.claude.json` through a lock and a temporary file next to it; the node allows those siblings of a listed file (the macOS profile in `agora-platform`), so
  its folder-trust answer and settings persist. Checked: it starts, shows the trust prompt (Needs you), saves the answer, and the next
  start is Idle. Not checked: signing in and working under confinement (the agent here was not signed in).
- Listing the per-user temp folder lets the agent read other programs' temp files of the same user. Without it, tools that honour
  `TMPDIR` (Python, Node, Rust) still work: the node gives each agent a temp folder of its own (PR #244), only yours from the moment it
  is made, and removes it when the agent's worktree is removed.

A confined agent on macOS writes only the parts of its checkout's shared `.git` a commit needs (`objects`, `refs`, `logs/refs`,
`packed-refs`, its own worktree admin folder); the shared `config` and `hooks` are read-only, so it cannot plant a hook or setting that
your git runs in the main checkout. Git run *inside the agent's worktree* is another matter: the agent can still rewrite that worktree's
`.git` file and its admin folder (`commondir`, `config.worktree`), so treat git there as running the agent's settings (the node's own
git switches off what it can, see T8b in the threat model). The node opens the shared folder only when its
`worktrees/<name>/gitdir` points back at the worktree and `.git` is a plain file, so a `.git` file the agent redirected or replaced with a link opens nothing new on the next start.

Measured with git 2.56 in a node-made worktree: status, add, commit, log, new branches and tags, checkout, stash, fetch, `pack-refs` and
deleting a branch work (a delete warns that it could not drop the branch's config section). Refused, because they write the shared
`config` or create folders in the shared `.git`: `git branch --set-upstream-to`, `git config`, `git remote add`, the agent's own
`git worktree add`, and `git gc` (so git's automatic gc cannot run either). Run those from your own checkout.

No other program acts for a confined agent on macOS (T16, measured 2026-12-04). What LaunchServices starts runs as you, outside the
sandbox: an app the agent wrote and started with `open -n` wrote into your home. So a confined agent cannot `open` anything: an app, a
file in its app, or a URL. A tool that opens a browser for a sign-in or a preview fails there; one that also prints the address still
works, and you open it yourself. The clipboard is closed too: `pbcopy`, `pbpaste` and a program's own copy and paste fail, so the agent
neither reads what you copied nor replaces it. Copying from its terminal in the window still works, and so does a program's terminal
copy (OSC 52): both go through the window, not the clipboard of the agent's process. Apple Events to another app
(`osascript -e 'tell application …'`) are refused. AppleScript inside the agent's own process (`do shell script`) still runs, confined.

### macOS: `worktree-offline`

`sandbox = worktree-offline` takes the same `sandbox.read` / `sandbox.write` lines and also cuts the network: the agent can connect only to
this machine (a local model on `localhost`), to unix sockets in its allow-list (its own mesh socket, its worktree, its private temp folder and what you list in `sandbox.sockets`); DNS, the internet, other
machines on the LAN, `/tmp`'s sockets (tmux, SSH agent) and other agents' mesh sockets are refused, and it cannot listen on a TCP port.
Anything that listens on this machine is reachable, though: a local HTTP proxy or an SSH tunnel on `localhost` reopens the network. Package managers and remote model APIs therefore fail by design;
use it for agents that work through a local model.

## Linux (Landlock)

**Not yet checked on a Linux machine**; the same tools need the same kinds of folders. Linux: please confirm or correct.

```
sandbox = worktree
sandbox.read = ~/.gitconfig, ~/.config/git, ~/.rustup, ~/.cargo, ~/.nvm
sandbox.write = ~/.cargo/registry, ~/.npm, ~/.cache
```

`/tmp` is writable to agents already.

A confined agent on Linux writes only the parts of its checkout's shared `.git` a commit needs (`objects`, `refs`, `logs/refs`, its own
worktree admin folder); the shared `config`, `hooks` and `info/` are read-only, so it cannot plant a hook or setting that your git runs in
the main checkout (G018, the same rule as macOS and Windows). Checked: status, commit, new branches and tags, fetch, rebase, stash and
switch work. A commit can also print `error: Unable to create '<checkout>/.git/packed-refs.lock': Permission denied` (git tries to
tidy its packed refs after updating the branch; seen on gmktec, 2026-12-03, t-936): the commit is made all the same, so check with `git
log` before taking that line for a failure. A confined agent on Linux **can't delete a branch or tag** (git locks `.git/packed-refs.lock`,
a new file in the shared folder that Landlock cannot grant alone) and **can't write the shared config** (`git push -u`, `git branch --set-upstream-to`, `git config`,
`git remote add`), the same as on macOS. Run those from your own checkout. A checkout below `/tmp` is the exception: every confined agent
may write `/tmp`, its `.git` included, so keep projects you confine agents in elsewhere. A hook or setting an agent wrote into a shared
`.git` before this change is not removed: look at `.git/hooks` and `.git/config` of checkouts agents worked in.

Landlock can only allow, so the node keeps its own folders closed by refusing instead: a confined start is refused
(`agent.sandbox_unavailable`) when a folder an agent is given contains the node's control token (`control_token_reachable`) or any other
folder of the node's own, its data folder (stored secrets, the session ledger, chat transcripts) or its manifests (`protected_path_reachable`,
#1114). Every agent may read `/usr`, `/lib*`, `/bin`, `/sbin`, `/etc`, `/opt`, `/proc`, `/sys`, `/run` and `/var` and write `/tmp`, so a
node whose `--data` or `--manifests` lies under one of them starts no confined agent; keep the node's folder under your home (`~/.agora`).
`agora doctor` names the folder. A `sandbox.read` or `sandbox.write` entry *inside* the node's data folder is not refused on Linux and opens
what it names: do not add one.

### Linux: `worktree-offline`

On a kernel with Landlock ABI 4 or newer (Linux 6.7), `sandbox = worktree-offline` takes the same lines as `worktree` and also refuses every
TCP connection and every port the agent binds with `bind` (t-10728). Landlock's network rules name ports, not addresses, so this machine is refused too:
unlike macOS, a local model on `localhost` over TCP is out of reach, and an agent must reach one through a unix socket. Every other IP
socket is refused by a seccomp filter (t-12328, ADR-0047 Amendment B): UDP (so the agent's own DNS queries and QUIC), ICMP ping, raw,
SCTP and multipath TCP sockets, packet and vsock sockets, and io_uring. A 32-bit program is ended at its first call, and a machine whose
kernel takes no seccomp filter refuses the level. Unix and netlink sockets stay, so a lookup through a local name service's socket
(systemd-resolved, avahi) still works, and a TCP socket that listens without `bind` still gets a port others can connect to.
Pathname unix sockets are as reachable as under `worktree`,
so a docker socket or an SSH agent the agent finds can reopen the network. Package managers and remote model APIs fail over TCP, as on
macOS. A kernel below ABI 4 refuses the level (`agent.sandbox_unavailable`); `agora doctor` says which case this machine is.

## Windows (restricted token, ADR-0050)

Confinement is **switched off** (`ENABLED = false`) until the maintainer turns it on. The design is ADR-0050 with Amendment B: a restricted token at
Low integrity, Low labels on exactly the folders an agent may write, attributes-only entries on the folders above them, and a refusal before start
when a folder the agent would be given lets `Users`, `Everyone` or your logon session write. Measured on Windows 11 with a real node and probe agents
(`AGORA_WINDOWS_CONFINEMENT=1`):

```
sandbox = worktree
# git: the global config, plus the target of any symbolic link in it (dotfiles)
sandbox.read = ~\.gitconfig, ~\.config\git, ~\dotfiles\git, ~\.cargo\bin, ~\.rustup
```

Works confined: `cmd` (pipes included), `git status`/`add`/`commit` (checkout on a data volume or under the profile), `node`, `python` (system-wide
installs), editing existing files, ConPTY input, output and resize. Refused: writing `~\Documents`, reading a user-private file, writing the main
checkout's `.git\hooks` from a worktree.

**Not supported confined on Windows: `sh`, `bash` and every other msys program (Git Bash).** They stop at start with
`NtCreateDirectoryObject(\BaseNamedObjects\msys-2.0S5-…): 0xC0000022`: msys creates a kernel object directory that a Low-integrity process may not
create, and a directory created in advance by the (Medium) node with a Low label did not help (measured). **Consequence: Claude Code's shell tool
on Windows runs commands through Git Bash, so a confined Claude Code agent cannot run shell commands.** Agents that run commands through `cmd` or
PowerShell are not affected. Run such an agent with `sandbox = off` until this is solved.

**Not supported confined on Windows either: a Node.js program starting a child with piped input or output** (#895). Measured with Node 26:
`child_process.spawnSync` fails with `EPERM` whenever a stdio stream is a pipe (the default); with `stdio: 'ignore'` or `'inherit'` the
child starts. The asynchronous `spawn` creates its pipes the same way and fails the same way (measured for ADR-0105). libuv creates each such pipe as a named pipe and opens the child's end by name. Windows gives a named pipe
created without explicit security its own default permissions (full access for the owner, the system and administrators, read for
`Everyone`), and a restricted token passes only what its restricting groups (the agent, `Everyone`, `Users`) are granted,
so that end cannot be opened for writing. **Consequence: a Node-based agent (Claude Code, Gemini CLI and others) that starts a tool or an MCP
server with piped stdio, Node's default, cannot do so when confined on Windows.** Bun has the same cause (Bun 1.4.5, `Bun.spawnSync` and
`child_process` with pipes: `EPERM` from `uv_spawn`), so Bun-built agents (Claude Code's own executable, WrongStack, opencode) are in the same
case. A Rust stand-in program (Rust's standard library, piped stdio included) and `cmd` start children confined. Real agents measured on
2026-12-01 ([review](../reviews/2026-12-01-windows-confinement-real-agents.md)): none of Claude Code, Codex and WrongStack works confined
as installed (their folders and homes under the profile are closed, besides the pipes). ADR-0105 keeps this confinement and puts the fix in libuv (libuv/libuv#5464): its stdio pipes should carry
the creating token's default permissions. Until a Node release carries it, run Node-based agents on Windows with `sandbox = off`.

**Windows PowerShell 5.1 does not start confined** ("Requested registry access is not allowed.", measured 2026-12-01), and PowerShell 7
installed from the Store cannot be reached (its alias in `WindowsApps` is under the profile). An agent whose tools run through PowerShell
cannot run them confined; `cmd` works.

**A program named by bare name in a manifest** (found on `PATH`) can read the folder it starts from: that folder and the files directly in
it, not the folders below. For an npm command shim (`%APPDATA%\npm\<name>.cmd`), the agent can also read the one package the shim runs
(`node_modules\<package>`), but not the other packages beside it. Nothing is opened when that folder is a root, your home or a folder above
it, a secret folder, `AppData\Roaming`, `Local` or `LocalLow` themselves, the temp folder, or one that holds the node's own files. Nor is
a package opened when the shim names more than one, or when it is a link or junction (`npm link`). A tool that needs more than that (a
folder below its own) needs that folder listed in `sandbox.read`. Its home (`~\.claude`, `~\.codex`, `~\.wrongstack`) must be readable and usually writable as well, which relabels the folder
that holds its login.

**Adapter and ACP (structured) agents cannot be confined on Windows** (#897). Windows confines terminal (PTY) agents only, so with any
`sandbox` level other than `off` such an agent is refused before anything is created: `agent.sandbox_unavailable` with
`reason = unsupported`. Run those kinds on a node with `sandbox = off` until this is solved.

What differs from macOS and Linux:

- **Reads are weaker** (Amendment B, 5): a file that grants `Users` or `Everyone` read (many data-volume folders, `Program Files`) stays readable to
  the agent. User-private files (`%USERPROFILE%`, the node's keys, another agent's folders) are refused.
- **A folder that every user may write is refused, not opened.** An allowed folder under `C:\ProgramData` (which lets `Users` add files) or with
  an `Everyone`/`Users` write entry anywhere below it gives `agent.sandbox_unavailable` with `reason = broad_write_grant`. Move the checkout, or
  remove the broad entry: keep only yourself and SYSTEM on the folder
  (`icacls <folder> /inheritance:r /grant:r "%USERNAME%:(OI)(CI)F" /grant:r *S-1-5-18:(OI)(CI)F`). That removes inherited entries only. Where
  the folder or something below it holds `Users` or `Everyone` as its own (explicit) entries, as on a checkout an elevated administrator made,
  the same refusal comes back: also remove them from the folder (`icacls <folder> /remove:g *S-1-5-32-545`, then the same with `*S-1-1-0`)
  and let everything below inherit only (`icacls <folder>\* /reset /T /C`).
- **On a data volume** (`D:` with the default ACL) the user may change a folder's permissions but not its label, so the start is refused
  with `reason = label_failed`. The node checks every file and folder of the allowed folders for this (and for broad write entries) before it
  changes anything, so a refusal found there changes nothing. Should labelling still fail later, the entries already added are taken back
  before the error is returned, which takes as long as adding them did. Agora never changes the folder's permissions by itself (ADR-0050
  Amendment B, decision 2): run `agora confinement prepare-folder <folder>` once for the checkout (t-2858). It cuts the folder's
  permissions to you, SYSTEM and Administrators, inherited by everything below, prints what it had and what it has now, and keeps what
  it had in the node's home; `agora confinement prepare-folder <folder> --undo` puts that back. It refuses a drive's root, your profile
  and the folders holding it, another user's profile, the Windows folder, Program Files and ProgramData, and a link, and changes
  nothing on a folder that already fits. Folders made before by some tools keep entries of their own (seen on a `D:` where another
  tool's sandbox writes them), so one below may still be refused: the command names it, and running it for that folder too fits it.
  `agora doctor`, run in the folder, says when this is needed. Or keep the checkout under your profile.
- **Every listed folder costs time at every agent start and stop**: the node adds an inheritable entry (and, for writable folders, a label) that
  Windows writes to every file below, then removes. Measured: a clone of this repository (about 1,200 files) starts in about 5 s; `~\.rustup`
  (about 100,000 files) in `sandbox.read` adds 20–30 s. List the narrowest folder that works, never a whole cache.
- **A half-listed tool can fail harder than an unlisted one.** With `~\.config\git` listed but its `ignore` file a symbolic link to
  `~\dotfiles\git\ignore`, git stops with `fatal: cannot use ...\.config\git\ignore as an exclude file`; unlisted, it only warns. List symbolic link
  targets too (`Get-Item <file> | Select-Object Target`).
- **git's packed refs are read-only**, so the shared `.git` folder's root stays closed (an ADR-0050 decision; widening it needs an amendment).
  Measured with git 2.56 and a `--worktree` agent:
  - A commit is made, but git prints `error: Unable to create '<checkout>/.git/packed-refs.lock': Permission denied`. Agents may read
    that line as a failed commit; check with `git log`.
  - `git branch -d` fails with the same error. Delete branches outside the agent.
  - Without `~\.config\git` in `sandbox.read`, git also warns `unable to access '...\.config/git/ignore': Permission denied`; it is
    harmless.
- **A confined dev server cannot share a port with a wildcard listener.** If another program already listens on `0.0.0.0` on that port,
  the agent's `listen(127.0.0.1)` fails with `EACCES` (an unconfined process may bind it next to the wildcard listener). Use a free port.
- **rustup needs `~\.rustup` itself** (`could not create home directory ... (os error 183)` when only one toolchain folder is listed).
- Not working yet: `cargo build` (`Access is denied` starting `rustc.exe`); npm's cache (`%LOCALAPPDATA%\npm-cache`) is too large to list per agent.
