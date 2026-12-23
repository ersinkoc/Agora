# Updating from 0.3.93 to 0.3.95 on Linux

On blackview, all 12 processes survived each ordinary update, including the two confined agents. A full stop with
`agora down --agents` ended all 12. With automatic resume on, both chats and the four terminal agents given saved
conversations returned in new processes. Their new inboxes did not receive the old runs' unread messages.

## Three passes

Each pass used a fresh home, project, PID namespace and private loopback network. One hub and one node ran on the
same machine with `resume = "auto"`. The eight terminal agents and two chats used `agora-fake-agent`. Two more
terminals ran plain shells. The installed services were outside the sandbox.

The published Linux x86-64 programs matched their release SHA-256 files
([0.3.93](https://github.com/ersinkoc/Agora/releases/tag/v0.3.93), prefix `1a59fd74`, and
[0.3.95](https://github.com/ersinkoc/Agora/releases/tag/v0.3.95), prefix `8c56d82c`). A local mirror signed with a test
key served the same bytes to `agora update`. After `agora down` and `agora`, both service version files said 0.3.95.
The original 0.3.93 keeper (PID 109) kept its start time in each pass.

| Pass | During the update | From starting down to a shell reply | From browser socket close to that reply | Unread before → after |
| --- | --- | ---: | ---: | --- |
| Quiet | No accompanying build | 2.872 s | 2.688 s | 1 → 1 |
| Build | One node build at nice 19, idle I/O, three jobs | 1.287 s | 1.041 s | 1 → 1 |
| Saved | Four terminal agents with saved session IDs | 2.961 s | 2.719 s | 2 → 2 |

These are upper bounds on the interruption. Chromium kept the window open and sent numbered echo commands until
it saw a reply. Probe spacing and reconnect timing vary. A single faster reply during the build says little about
the effect of load. The window offered to reload after the update.

## Processes and screens

Each PID below was the same before and after the ordinary update. The Linux process start times matched too.
The state and visible output columns apply to all three passes except where marked. The last column gives the
result of the later full stop, once the working chat had completed its turn.

| Agent | Quiet PID | Build PID | Saved PID | State | Screen or mail before and after | After a full stop |
| --- | ---: | ---: | ---: | --- | --- | --- |
| 1 | 111 | 111 | 111 | unknown | up | Auto in Saved only |
| 2 | 136 | 136 | 136 | unknown | up, one unread | Auto in Saved only |
| 3 | 160 | 162 | 160 | unknown | line3999 and ready-long | Start again |
| 4 | 183 | 185 | 183 | unknown | ready-term, in Saved up and one unread | Start again |
| 5 | 206 | 208 | 207 | unknown | ready-term | Start again |
| 6 | 230 | 232 | 231 | unknown | ready-term | Start again |
| 7 confined | 266 | 268 | 267 | unknown | ready-caged | Auto in Saved only |
| 8 confined | 302 | 304 | 303 | unknown | ready-caged | Auto in Saved only |
| 9 chat | 331 | 333 | 332 | working | STARTED, went idle when released after restart | Auto |
| 10 chat | 362 | 365 | 363 | idle | Hello | Auto |
| 11 shell | 389 | 392 | 390 | unknown | SAMPLE10 | Start again |
| 12 shell | 414 | 417 | 415 | unknown | SAMPLE11, then live echo | Start again |

## After stopping the keeper

Each `agora down --agents` reported “Stopped 12 agents.” No fake agent or shell survived. After `agora`,
the node logged 12 interrupted, 2 to bring back and 10 without a session in Quiet and Build. In Saved the counts
were 12, 6 and 6. No agent fell outside policy, hit the limit or was in cooldown. See
`crates/agora-node/src/daemon/node.rs` lines 1476–1492 at v0.3.95. The other rows said “Stopped with its machine”
in the window and `interrupted` / `start-again` in the agent list.

In Saved, the fake kinds declared session ID arguments, resume arguments and a session file pattern. The test
seeded four matching JSONL records. All four IDs appeared on the new processes, including both confined ones.
This checks which conversation the node requested. Only a real provider could confirm how it restores its contents.

Before the full stop, both direct messages were in the node's inbox files. Afterwards both were still in the node
event log and hub database, and neither was in the inbox files. Agent 2 resumed automatically and received only
four presence notices. Agent 4 started a new conversation with `agora agent resume agent-4 --again` and received
an empty inbox. The ordinary inbox belongs to one run (`crates/agora-node/src/inbox_store.rs`, lines 1–14).
Handle pending agent messages before a full stop.

## Not tried

Real providers, installed login services, Windows (macOS: below), separate machines, public network delivery and
production signature verification. The long terminal wrote 4,000 numbered lines. We checked the visible tail
before and after the update, without comparing every line of scrollback.

## macOS

The published Apple silicon programs, on the Mac of the project (macOS 27.2), the same day. Everything ran in one `sandbox-exec` sandbox: it may
write only to its scratch folder, reach only this machine, signal only its own processes, and start neither `launchctl` nor `security`; the
person's own Agora, login entries and keychains cannot be read. The person's login entries, program and running Agora were the same before
and after. A local host served the release's own files with their own signatures; no other key was pinned.

- **`agora update` checks the release's signature by itself.** With one byte of the program changed it said that a file did not match its
  checksum, with one letter of the manifest changed that the signature did not check out; 0.3.93 stayed. The real files were taken, and
  the program is the published one byte for byte (`b0afb046…`).
- **Eight agents kept their process over `agora down` and `agora`:** the 0.3.93 keeper, six terminal agents, a chat and a shell, all with the
  process and start time they had; hub and node were new processes and said 0.3.95.

| Agent | Process before → after | State | Screen before and after |
| --- | --- | --- | --- |
| Six terminal agents | 43143, 43157, 43236, 43274, 43304, 43318, all unchanged | unknown | each its own line; the third the end of 4,000 lines and `ready-long` |
| Chat | 43352 unchanged | idle | not drawn; it took a prompt after the update |
| Shell | 43368 unchanged | unknown | a variable set before the update is still there |

- **Mail:** the second agent's one unread message stayed unread, and a message sent after the update reached it.
- **Time:** stopping took 0.23 s, starting 0.63 s; the shell answered a new line 1.06 s after the stop began (one run, quiet agents).
- **A full stop** ended all eight. After `agora` the chat offered Resume and the others Start again; `agora agent resume agent-1 --again`
  started a new conversation with an empty inbox, as on Linux.
- **Found (F518769):** each restart writes the "joined this workspace" notice of agents that never left into the others' inboxes again (6
  became 12 in one inbox). The mesh means to say it once.

Not tried on macOS: a confined agent (its own `sandbox-exec` cannot start inside this one), the window during the update, the login service,
a chat in the middle of its work, the screen's older lines, the Intel program.

## 0.3.93 to the 0.3.96 candidate on macOS (t-13719)

The same day, the published 0.3.93 and a release build of `0e21d0b38` with its version raised to 0.3.96, on macOS 27.2.1 (Apple silicon), in
an own home and one sandbox as above: nothing of the person's Agora, its ports, login entries or keychain could be reached, and their
program, processes and login entries were the same before and after. `agora update` ran as a person types it, but against a local host and a
test key; the release's own signature was checked with 0.3.95 above. A browser window stayed open the whole time.

| | 0.3.93 → candidate | candidate restarted | `agora down --agents`, then `agora` |
| --- | --- | --- | --- |
| Keeper and 8 agents (three terminal, one of 400x60, a shell, three chats) | all kept, same process and start time | all kept | all ended; the chats came back by themselves in new processes, the terminals and the shell say Start again |
| From `agora down` to the shell's reply | 2.07 s (1.29 s in a run before) | 1.73 s | stop 3.7 s, start 1.3 s |
| Window without a connection | 1.3 s | 0.5 s | 4.0 s |
| Unread message | kept, read normally later | kept | not in the new inbox |
| "Joined" notices in all inboxes | 15 → 15 | 15 → 15 | new inboxes |
| The 400x60 screen | 23,541 backgrounds and the last line, as before | the same | gone with its agent |
| Chat in the middle of an answer | stayed working, said the rest | the same | the answer ended there |
| Request waiting for an answer | shown again, Allow worked; its age and its 10 minutes began again | the same | not tried |

The window said "Cannot reach your Agora. Retrying…", came back by itself and offered "Agora was updated. Reload to continue."
`agora doctor` ended with "Everything Agora needs is in place."

**Found (F518958), not new in 0.3.96.** With a checkout on one machine only, a card that an agent made is missing from `task_list` and
`workspace_status` after a restart, while the window still shows it, "Doing" with its agent. The node keeps such a board over a restart only
with `board.local_review`. A project shared by two machines keeps its board on the hub.

Not tried: real agents, a confined agent, the login service, the keychain, a Mac that is joined to a hub on another machine, the app's own
update, and older lines of the large screen.

### On the Mac, in this order

1. Have the agents finish what must not be repeated, and read their waiting messages. An ordinary update keeps both; this is for step 6.
2. `agora update`. It checks the release's signature by itself and replaces only the program. It names the app in `/Applications` if that is
   older: the app has its own installer.
3. `agora down`, then `agora` (`agora --ui none` where no window is wanted). Without `--agents` every agent goes on; the window is away for
   one or two seconds.
   In a project with a checkout on this Mac only, the agents forget the board's cards at this restart, while the window still shows them:
   note open cards first.
4. `agora status`: both lines must say the new version. On a joined Mac also look that it says "connected to". If macOS asks whether `agora`
   may find devices on the local network, allow it: a new program can be asked again. A hub reached through Tailscale did not need it.
5. Press **Reload** in the open window. Answer a waiting request there; it is still open.
6. Only if the keeper itself must become the new version: `agora down --agents`, then `agora`. This ends every agent. Chats and agents with a
   saved conversation come back, the others wait with Start again, and messages not read by then stay behind.
7. The app: open the release's disk image and copy Agora to Applications. The new app can be asked once for the keychain entry of the old
   one, and an image downloaded with a browser is blocked until **System Settings > Privacy & Security > Open Anyway**.
8. If the Mac starts Agora at login: `agora service status` must name the home in use. An entry for another home would start that one.
