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

Linux, macOS and Windows. It needs Git, Node.js 24, `ssh-keygen`, Chromium or Chrome and, for a published version, `gh`; Linux and macOS
also Python 3, Linux also Bubblewrap. A run takes about four and a half minutes, on Windows about six and a half; several `--from` run side
by side on Linux and one after another on macOS and Windows. It exits with 1 when one check is false or a run did not reach its end, and
then keeps its folder (logs and pictures) and prints where.

| Option | What it does |
| --- | --- |
| `--from`, `--to` | A published version, downloaded and checked against its checksum and the release key, or the path of a program. A program built here is signed with a key made for the run, which the scratch homes pin instead of the real one |
| `--events N` | A hub with much data: before the update, `N` resource reports of a third machine, which is then away, are written into the stopped scratch hub. 1,000,000 of them make a database of 93 MB |
| `--copied-program` | The second machine's service runs a copy of the program beside the one `agora update` replaces |
| `--mixed HUB,NODE` | Nothing is updated: `desk` runs the hub and a node on the first version or program, `lin` a node on the second, and both keep working together, over a restart of `lin`'s node too. It may be given several times and without `--from`. Give release builds or stripped programs: a debug build of 300 MB is refused by `agora update` ([what a mixed run showed](../reviews/2026-12-24-mixed-versions.md)) |
| `--flow` | Instead of the usual checks, flows a person signed stand across the update ([below](#with-flows-under-way)). It works with one `--from` or several |
| `--keep` | Keeps the folder after a good run too |

`--events` and `--copied-program` are for Linux. `AGORA_FAKE_AGENT` names another fake agent. On Linux `TMPDIR` says where the folder
goes; keep it short, socket paths are limited. On macOS it is `~/.agr-…`, on Windows a folder in `%TEMP%`.

## What it runs

On Linux everything is inside a sandbox with its own processes, network and home. It sees no installed service, no person's home, no
account and no real hub, and what it started ends with it. macOS has no such sandbox: there every Agora program runs under a Seatbelt
profile that denies `launchctl`, the keychain, the clipboard, `~/.agora`, writes to `~/Library` and `/Applications`, and every network
address outside the machine; its home is a scratch folder with a free port, and at the end the processes whose command names that folder
are ended by their numbers. Windows has no fence at all: each machine gets a home, a user folder and a port of its own by its environment,
what is left at the end is ended the same way, and the run fails when the person's own Agora processes are not the same as before it. Two
machines, `desk` (hub and node) and `lin` (node), run under `agora supervise` and restart
as their systemd units do it: SIGTERM, then a new start. On Windows they are restarted as a person does it, `agora down` and then `agora`,
which restarts `desk`'s hub and node together. Ten fake agents work on them: two chats on `desk`, one in the middle of a turn,
three agents with mesh tools, and a terminal that prints ten lines a second; on `lin` a chat, two with mesh tools and the same terminal. A
browser window stays open and is never reloaded.

First an update that fails: the new hub takes `desk`'s store, serves, and then answers nothing more. After its
minute the supervisor puts the old program back by itself; that hub must serve again on the store the new one had, with the same agents
and with every event, setting, user, device and audit row from before. This adds about two minutes to a run.
The hanging program is a shell script; on Windows a small one the run makes with the C# compiler that comes with Windows.

The order is the one for real machines: the hub, then the node beside it, while `lin` stays on the old version; then `lin`. After each step:

- the same agent processes (process number and start time), and each agent listed as running;
- the conversations, and the terminals, which go on and still begin at their first line when scrolled up, or at the first of the last 2000,
  which is what a node keeps;
- messages between the agents, on one machine and in both directions between the two;
- a mesh wait that was held over the restart: it is answered, and the message sent meanwhile arrives;
- `agora status` and `agora doctor` end well.

At the end the turn that ran over the update finishes and a chat answers a new prompt. Then `desk`'s node restarts once more: an agent
started with the new version holds a mesh wait over it and must get the message itself, not an error (from 0.3.99 on). Last,
`lin` runs the new version's own `agora update` in a terminal, for its own version by name: the next update depends on it, and from
0.3.99 on it makes `wing`. Its node then restarts while a stop of an agent that does not answer is under way: the agent must stay
stopped.

Then what was there before the update is looked for again: a message left unread on each machine, a card and a lease, every event and
setting of the hub, each node's ledger of agents, the conversations and the inboxes. A table of over 100,000 rows is
compared by its number of rows and one hash over them. `desk` is stopped and started as a person without a
login service does it (`agora down`, then `agora`). Last, both machines go back with `agora update --version` and the old number: the
agents live on, the same things are looked for once more, and the old version starts a new agent.

### With flows under way

`--flow` signs eight flows in the window, four on the board both machines share and four on one `desk` keeps alone, each with one card. When
the update comes, one card is in an agent's hand, one at its reviewer, one waits for the person's Accept, and one was given back by its agent
and is blocked by the flow. After `desk`, after `lin` and after the way back: the same agent processes, every card as before, and no card
given once more. Then each card goes to its end in the window (the blocked one with "Give back to the flow"), a new card is given, a message
left unread is there once, and the leader was told each thing once. It is a run of its own, beside the usual one.

The times the
window, the hub's port and each node were away are printed; they are measurements, not checks. On blackview, 0.3.97 to 0.3.98
(2026-12-23): the window was without a connection for about half a second with an almost empty hub. With 8,000,000 events (759 MB) the hub
read its log again and its port was closed for 5.1 s. That is one thread's processor time: in a second run, when the processor was busy,
the window was away for 17.7 s.

## What it does not show

- Windows: the start at sign-in, the desktop app, the hub's restart without its node, and the second name `wing`, which `agora update` makes in a
  terminal only.
- launchd, the macOS question about the local network after a new program, and confined agents on macOS.
- systemd itself, and the root step of a machine whose services run a root-owned copy: the protected updater, its path unit and the
  AppArmor profile need root and change the machine. `--copied-program` only replaces the copy, without root, and says so in the result.
  Check such a machine by hand as [the install guide](../guides/install.md) says.
- Real agents and accounts, and the mix of events of a real hub.
- `agora update` itself when the candidate still carries the number of the version it comes from: the program is then put in place by
  hand, and the result says so.
