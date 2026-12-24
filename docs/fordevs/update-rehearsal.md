# Rehearse the update before a release is published

`scripts/update-rehearsal.mjs` plays the update people will do: from versions they run to the candidate, with agents at work. It is a
step before every release: **from the last two published versions to the candidate** (the program built from the release commit, or the
published files right after the release). A false check stops the release until it is explained or fixed.

```sh
cargo build -p agora-fake-agent
export PW_DIR=/path/to/folder/containing/node_modules    # holds node_modules/playwright-core
export CHROME=/path/to/chrome
node scripts/update-rehearsal.mjs --from 0.3.96 --from 0.3.97 --to /path/to/the/candidate/agora
```

Linux only. It needs Bubblewrap, Git, Node.js 24, Python 3, `ssh-keygen`, Chromium and, for a published version, `gh`. A run takes about
two minutes; several `--from` run side by side. It exits with 1 when one check is false or a run did not reach its end, and then keeps
its folder (logs and pictures) and prints where.

| Option | What it does |
| --- | --- |
| `--from`, `--to` | A published version, downloaded and checked against its checksum and the release key, or the path of a program. A program built here is signed with a key made for the run, which the scratch homes pin instead of the real one |
| `--events N` | A hub with much data: before the update, `N` resource reports of a third machine, which is then away, are written into the stopped scratch hub. 1,000,000 of them make a database of 93 MB |
| `--copied-program` | The second machine's service runs a copy of the program beside the one `agora update` replaces |
| `--mixed HUB,NODE` | Nothing is updated: `desk` runs the hub and a node on the first version or program, `lin` a node on the second, and both keep working together, over a restart of `lin`'s node too. It may be given several times and without `--from`. Give release builds or stripped programs: a debug build of 300 MB is refused by `agora update` ([what a mixed run showed](../reviews/2026-12-24-mixed-versions.md)) |
| `--keep` | Keeps the folder after a good run too |

`AGORA_FAKE_AGENT` names another fake agent. `TMPDIR` says where the folder goes; keep it short, socket paths are limited.

## What it runs

Everything is inside a sandbox with its own processes, network and home. It sees no installed service, no person's home, no account and no
real hub, and what it started ends with it. Two machines, `desk` (hub and node) and `lin` (node), run under `agora supervise` and restart
as their systemd units do it: SIGTERM, then a new start. Eight fake agents work on them: two chats on `desk`, one in the middle of a turn,
two agents with mesh tools, and a terminal that prints ten lines a second; on `lin` a chat, one with mesh tools and the same terminal. A
browser window stays open and is never reloaded.

The order is the one for real machines: the hub, then the node beside it, while `lin` stays on the old version; then `lin`. After each step:

- the same agent processes (process number and start time), and each agent listed as running;
- the conversations, and the terminals, which go on and still begin at their first line when scrolled up;
- messages between the agents, on one machine and in both directions between the two;
- a mesh wait that was held over the restart: it is answered, and the message sent meanwhile arrives;
- `agora status` and `agora doctor` end well.

At the end the turn that ran over the update finishes and a chat answers a new prompt. Then `desk`'s node restarts once more: an agent
started with the new version holds a mesh wait over it and must get the message itself, not an error (from 0.3.99 on). Last,
`lin` runs the new version's own `agora update` in a terminal, for its own version by name: the next update depends on it, and from
0.3.99 on it makes `wing`. Its node then restarts while a stop of an agent that does not answer is under way: the agent must stay
stopped. The times the
window, the hub's port and each node were away are printed; they are measurements, not checks. On blackview, 0.3.97 to 0.3.98
(2026-12-23): the window was without a connection for about half a second with an almost empty hub. With 8,000,000 events (759 MB) the hub
read its log again and its port was closed for 5.1 s. That is one thread's processor time: in a second run, when the processor was busy,
the window was away for 17.7 s.

## What it does not show

- macOS and Windows: their sessions rehearse there.
- systemd itself, and the root step of a machine whose services run a root-owned copy: the protected updater, its path unit and the
  AppArmor profile need root and change the machine. `--copied-program` only replaces the copy, without root, and says so in the result.
  Check such a machine by hand as [the install guide](../guides/install.md) says.
- Real agents and accounts, and the mix of events of a real hub.
- `agora update` itself when the candidate still carries the number of the version it comes from: the program is then put in place by
  hand, and the result says so.
