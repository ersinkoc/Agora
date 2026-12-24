# Machines on different versions around 0.3.99

Machines are not updated at the same moment. This says what a person or an agent sees while a hub, a node or an open window is older
than the others, for everything that changed between 0.3.98 and `b422602ba` and crosses the wire.

The table was made by reading the code of 0.3.96, 0.3.97, 0.3.98 and main. The pairs below were then run.

**Result.** Nothing is worse than when both sides are on the older version. No message changed: `schema/` and
`crates/agora-protocol/src` are the same in 0.3.96, 0.3.97, 0.3.98 and `b422602ba`. Only values inside existing messages and the
behaviour behind them differ. The hub's page comes from the hub, so an old window with a new hub is a page left open during the hub's
update; it is on the new version after a reload.

| Change | Old hub, new node | New hub, old node | Old window, new hub |
| --- | --- | --- | --- |
| A post to a channel names who did not get it (`not_delivered`) | The poster gets only `delivered_to`, which counts an agent that refused its copy, as before. | The poster gets the names, also from an old node: it passes the hub's answer on unread. The answer can take 3 seconds when a machine is silent; a node waits 10. | Not shown in a window. |
| A full inbox makes room for a machine that has nothing in it | Works: the receiver's node decides. | An old receiver still refuses. A channel post's sender is now told; a direct message's sender always was. | Not shown in a window. |
| A prompt that was not sent keeps its words, with **Send again** | The old hub's page says that 1 waiting prompt was not sent, once for each prompt (at most 8 wait), without the words. | One notice for all, without words and without **Send again**, as before. | As with an old hub, until the page is reloaded. The words are in the node's notice and show then. |
| The conversation of an agent that ended before its node restarted | The node sends it and the old page shows it. | The node answers `agent.not_found`. The new page says the conversation could not be read and offers to try again. | With a new node it shows. With an old one the page says that nothing was said yet, as before. |
| `inbox_wait` goes on through a node's restart | No difference: this is between an agent and its own machine. | An old machine's agent gets `mesh.unavailable`, as before. | Not shown in a window. |
| Only the hub's machine keeps releases for the others | No difference: `agora update` decides this on each machine. | An old machine with a leftover hub folder still stores about 200 MB a release. | No difference. |
| A plain terminal reads Idle after its machine restarted | The old page says that its state is unknown, as before. | Idle: the page decides it, whatever the node's version. | As with an old hub, until the page is reloaded. |
| A permission whose answer was lost says that it may be in force | The old page shows it as a failure, as before. | Right for every node: the page decides it. | As with an old hub, until the page is reloaded. |
| `node.offline` says whether the command had reached the machine (`relayed`) | Without the parameter the page says that it may have been done. | Right for every node: the hub adds it. | The page ignores it. |
| Stop refuses for a program that was renamed since (`agent.still_running` with `reason`, `pid`) | The hub passes it on. Its older page offers Stop, and answers with the plain sentence without the number. | The old node says that it stopped the agent although the program goes on, as before. | As with an old hub, until the page is reloaded. |

The other changes stay on one machine: `agora status` and `agora doctor`, the time limit of commands that ask the local service, the
installers and the second program name. The time limit asks `control.auth` first, which nodes since 0.3.96 answer with or without a token.
A new `agora` therefore works with a node that has not restarted yet.

## What this means for the order of an update

- Hub first, as ADR-0019 says. Its page then explains what an older machine cannot do, instead of staying empty.
- An agent on a machine that joined lately reaches a full inbox only once the *receiver's* machine is updated. Until then a channel post
  says who missed it.
- A page left open during the hub's update keeps working. Once its link comes back it asks the hub for its own program file, finds it
  gone, and says once, quietly, that Agora was updated, with Reload (`net/bundleUpdate.ts` and the window's update notice, t-5959; seen in
  a real update on macOS on 2026-12-23). Nothing reloads by itself, and a reload keeps unsent drafts. A part it has not loaded yet says
  the same in its place. So no step of an update has to tell people to reload; they can, to get the new page at once.

## The run

`scripts/update-rehearsal.mjs --mixed HUB,NODE` keeps two machines on their versions: `desk` with the hub and a node on one, `lin` with a
node on the other. Linux, 2026-12-24, fake agents, a headless Chromium window. *New* is a debug build of `c5ab3b24d` with its version raised
to 0.3.99; 0.3.96 and 0.3.98 are the published programs. The table's last two rows came later and were only read.

| Seen | Hub new, node 0.3.96 | Hub 0.3.98, node new | Hub 0.3.98, node 0.3.96 | Both new |
| --- | --- | --- | --- | --- |
| Both join, eight agents start, chats and terminals show in the window | yes | yes | yes | yes |
| Messages both ways, before and after `lin`'s node restarts; a channel post | yes | yes | yes | yes |
| A prompt typed in the window is answered | yes | yes | yes | yes |
| The window closes `lin`'s chat in the middle of a turn; the waiting prompt says **Not sent** | yes | yes | yes | yes |
| After the restart the other agents are the same processes | yes | yes | yes | yes |
| The closed chat in a window opened after that restart | "This agent's conversation could not be read from its machine. Try again" | the conversation, without those words | "Nothing said yet. Tell it what to do below." | the conversation, with the words of the prompt that was not sent |
| `agora update --check` on each machine | the older one is offered 0.3.99, the new one is the newest | the same | both are offered 0.3.99 | both are the newest |

No log had a panic. The first column is how a machine left on 0.3.96 stands beside an updated hub.

**Found, not a matter of versions:** closing a chat that does not answer takes up to 6 seconds. When its node restarts within that time, the
close is lost. With a new node the agent went on working; with 0.3.96 it ended and was brought back (`resume = "auto"`).

Not run here: a full inbox, an update that the window sends to an older machine and a page left open while its hub is updated (both below, on
macOS), Windows, real agents.

## Machines that stay on different versions

The same day on macOS: hub 0.3.100 (a train of the changes after 0.3.99) with nodes 0.3.96, 0.3.98 and 0.3.99; hubs 0.3.98 and 0.3.99 with
a node 0.3.100; and a 0.3.98 window left open, not reloaded, while its hub was updated. Fake agents, a headless Chromium window; every step
also ran on a machine of the hub's own version.

Work went on in every pair: starting, prompting, the three answers to a permission, closing, a terminal, changed files and their diff,
giving a card, handing one on at its checkpoint, messages, leases and the board between agents, and a helper on the other machine. The window
updated the three older nodes one after the other in 3 seconds, and their agents kept running. The window left open says that Agora was
updated and to reload; the Map, not loaded before, says so in its own place.

One thing goes wrong without a clear word. When the target machine's Git does not answer in time during **Hand on**, a node 0.3.100 answers
`task.checkpoint_unchecked`, which a window of 0.3.98 or 0.3.99 does not know: it says "The board could not complete this request." Nothing
has moved. A hub of 0.3.98 with an old node says a sentence with a hole there instead ("does not have yet"). It is rare, and the new page
says it right, so it stays: update the hub and reload.

Not run: a full inbox, a terminal agent's permission hook, a hand-on by a leader, real agents, WebKit.
