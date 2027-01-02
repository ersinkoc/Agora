# What Agora ends and removes (2027-01-02)

**The rule: what cannot be proved to be ours at that very moment is left alone.** A name or a number alone is no proof; a start time, a
record of our own, a lock, a held handle or standing inside is. Who adds a place that ends a process or removes a file adds its row here.

Made by reading the product's code on Linux (t-19517), tests left out. The Windows code was read and not run. Six macOS rows were tried
as well (the end of this page). Not read line by line: the root step's own file moves, the install scripts, the desktop app, the
website and `scripts/`.

## Ends a process

| place | chosen by | proof at that moment | verdict |
|---|---|---|---|
| own children everywhere (git, gh, curl, checks, adapters, ssh tunnels, mcp bridge) | Child handle | not collected yet; group signalled only before it is collected (try_wait_group, kill_process_tree, end_started_step) | good |
| terminal/adapter session, unixhold.rs | session number | leader ended but not collected; each member through a pidfd (Linux) or audit token (macOS), session read after it | good |
| agora down: supervisor, holder (frontdoor.rs) | run/*.lock, hold.pid | pid + start time, pidfd; lock folder must be this user's | good |
| standby move, node put back (standbymove.rs, supervise.rs) | the supervisor's child as the lock names it | start time, pidfd | good |
| left tunnels (hubcli.rs end_left_tunnels) | file ssh-children | pid + start each; nothing while the hub that wrote it runs | good |
| keeper ended by force (keeper_end.rs) | ledger | pid, start, boot, name; each again before its signal; never by group | good |
| agent in a keeper that answers a start, which the ledger does not list, lists as ended or under another keeper (workers.rs take_up_of) | the keeper's own list | the keeper of this home ends its own child; after a lost ledger too, where the second copy does not name it | by decision, ADR-0079 Amendment A |
| process an earlier node started and did not take up (spawn_record.rs reconcile) | the node's own spawn record | pid + start time, read again before the end; one that cannot be read is kept for the next start; after a lost ledger it is ended too | by decision, t-6465 |
| stop left by an earlier node, adapter's children, job's left sessions | own record | start + boot + name; unknown = left alone and logged | good |
| browser of an agent | pid from the window | must stand below the agent now, start time, never the agent itself | good |
| agent scope | scope name of the agent's pid | t-19510: node and starter stand elsewhere, agent is the oldest | good |
| orphan job scopes | unit name with the node's pid | that node gone, or younger than the oldest member; a member whose start cannot be told: left alone | good |
| empty agent scopes | unit name | older than 30 s and empty when looked at, and the name is never used twice; the stop is by name | good |
| parent watch (-child) | group number | pidfds of both; group seen non-empty before the signal | good |
| Windows jobs, ConPTY | handle | handle held, birth compared | good |
| terminate_process(pid), a number alone | number | its callers prove it first: supervise.rs with its own live child, terminate_if_started on macOS and Windows with the start time | microseconds between look and signal |

## Removes a file or a folder

| place | chosen by | proof | verdict |
|---|---|---|---|
| worktrees (workspaces.rs, git.rs) | node's record | claim with pid+start, no agent in it, held folder in place, work looked for first; branch never deleted | good |
| build output | name + marker file | git says ignored and nothing tracked, real folder, held, users asked again before each | good |
| session folders of forgotten agents | agent id | own home only, and only by a whole ledger (knows_all) | good |
| hooks, mail, pictures, job recipes, terminal modes, plugins at a start | agent or run id | data.lock held; taken-up and left-running agents spared, and every agent a lost ledger may have forgotten, until the machine starts again | good |
| job targets and logs | 16/32 hex name | own folder; not in use, renamed aside under the lock | good |
| index copies, snapshots, staging, `.tmp-<pid>` | exact own name | data.lock or update lock, or age | good |
| accounts | checked id | never the chosen one; a journal says which copy is whole | good |
| agent installs, launchers | version name | install lock; never what the launcher leads to | good |
| adapter packages (adaptercmd.rs) | name + version | none against a second install at the same moment | follow-ups row |
| service unit (Linux) | fixed name | first line is Agora's marker; another folder's is left by our own steps, named before removal when the person asks | good |
| AppArmor profile | fixed name | byte for byte ours | good |
| socket file | path | flock beside it, is a socket, does not answer | good |
| role lock | path | under its guard, only while it names the same pid and start | good |
| hub database, restore, import, raise | path | Alone; the old one is moved aside, never deleted | good |
| hub backups, releases, known | exact own name | own folder, newest kept | good |
| standby copy | fixed names | real folder, no link | good |
| Codex plugin folder in ~/.codex | agent id | the node's own list of folders; two nodes of one user with an agent of the same id share the folder | known limit, ADR-0122 |
| file named by a manifest's [mcp] path | path in the worktree | no link followed; what stands there is replaced (docs/specs/agent-manifest.md); the built-in kinds name a file of Agora's own | known |

## Tried on macOS

2027-01-02 (t-19519, macOS 27.2), in scratch homes, with stand-in programs only. Nothing that was not ours was ended or removed.

- *A session ended through audit tokens*, 20 ends each: a member that starts a child every 0.2 ms or without a pause leaves nothing behind (up to
  1,501 members, 68 ms at most); one that replaces itself every 0.2 ms or faster was left in 3 to 10 of 20 ends, every 1 ms in none. The
  log now says when the last look still found members (t-19521).
- *The parent watch*, 550 runs with two programs beside it: neither was ever signalled. What a child that ended first had started stayed in 250 of
  250; since t-19521 it ends when the parent goes within 2 s: 0 of 250.
- *The start time* is exact to the microsecond; of 300 programs started one after another the nearest two were 588 µs apart.
- *`agora down --agents`* with three locks and a keeper's note that name living programs, each start off by 1 µs: all four lived, the locks went,
  the note stayed.
- *The keeper ended by force* while it hung, one entry of its ledger naming another program: the real agent and the keeper ended, the other
  program was named and sent nothing.
- *The login job's file*, in a folder and with a `launchctl` of the trial's own: another program's file or a link at its name is refused and stays;
  a file put there at 0 to 180 ms of a removal was still there in 120 of 120.
