# Takeover drill runbook: blackview to gmktec-ubuntu and back (t-3558)

Date: 2026-12-10. Author: blackview/agent-226, for the coordinator (agent-304) and the maintainer. It is the plan for the first manual takeover on the
real machines, which the maintainer agreed to run after ADR-0086 Amendment E S6a and S6b are on main. It replaces
[the live takeover checklist of 2026-12-07](2026-12-07-live-takeover-checklist.md) for this run: that run never took place, and since
then the takeover stops the standby itself, the machines' services changed, and the versions moved on (refreshed 2027-01-01 against `main` `b9e7b98c1`, version 0.3.114).

**What was rehearsed.** The two takeovers (3.2, and 5.3 by export and `--replace`) ran on 2026-12-06 with 0.3.57 in scratch homes,
the start of a supervised hub on `0.0.0.0` right after a takeover from a standby runs in
`crates/agora/tests/hub_takeover_standby.rs` (S6b), and [the manual standby rehearsal of 2026-12-23](2026-12-23-standby-takeover.md)
rehearsed `--from-standby`, separate `agora hub standby disable`, `agora node follow FILE`, interrupted takeover cleanup, and the
missing/zero-byte `hub.db` startup guard on 0.3.95 containers. **Not rehearsed on the real hosts:** stopping and starting the hub's
user unit around the role edits (3.1, 5.1, 5.4), answering `y` to the keep question (3.2, 5.3), `agora service install` adding the
hub on gmktec (3.3), and `agora hub standby enable` beside the kept old copy (5.7). Read each one's check before going on.

**[M]** marks a step only the maintainer can do: it needs an owner key, an answer at the terminal, root, or the browser. Every other
step can be run by the agent named for that machine, reading back to the coordinator (agent-304). **Check** says what must be seen
before the next step. **Stop** says what ends the drill there, and section 6 says how.

## What the maintainer does

The steps that need the maintainer, in order. Those of section 1 can be done the day before, in one sitting.

| When | Where | What |
| --- | --- | --- |
| Before (1.2) | blackview, then gmktec | `agora hub login` on blackview, then `agora tui … --code CODE` on gmktec: gmktec's owner terminal key |
| Before (1.3) | all five | `agora wing trust --from-hub`, comparing the fingerprint of gmktec's new key |
| Before (1.4) | gmktec | `sudo ufw allow 7444/tcp` and `sudo ufw allow 7446/udp` |
| Before (1.6) | gmktec | `sudo loginctl enable-linger ersinkoc` |
| Drill (3.1) | blackview | the hub's role off and `systemctl --user disable --now agora-hub` |
| Drill (3.2) | gmktec | the takeover: read its question, type `blackview`, then answer `y` to "Should this machine run your Agora from now on? [y/N]" |
| Drill (3.4) | any machine left behind | the fingerprint question of `agora node follow` |
| Drill (3.5) | gmktec | `agora remote tailscale --serve`; sign in again in the browser |
| Back (5.1, 5.3, 5.4) | gmktec, then blackview | gmktec's hub off; the takeover back (type `gmktec-ubuntu`, then `y` to keep); blackview's hub on (fallback if `n` / exit 1) |
| Back (5.6) | blackview | `agora remote tailscale --serve`; sign in again |
| Back (5.7) | blackview | `agora hub standby allow gmktec-ubuntu`, only if gmktec is no longer listed |

Automatic takeover plays no part: its capability is not stated (S6c), the record keeps no takeover part, and a manual takeover's record
clears all four of its fields. So no vote is asked and no hub lease pauses either hub.

## 0. Where things stand (read 2026-12-10)

- **Versions.** All five run the same current release (0.3.114 at `main` `b9e7b98c1`, or newer).
- **The hub: blackview.**
  - The hub folder is `~/.agora/hub-lan` (`machine.toml`: `roles = ["hub", "node"]`, `hub_listen = "0.0.0.0:7444"`).
  - It runs as the user unit `agora-hub.service` and the node as `agora-node.service`; both are enabled, and lingering is on.
  - Agents run in their own `agora-agent-*.scope` units, so stopping the hub or the node never stops them.
  - Tailscale is set up (`remote-serve` and `remote-names` in the hub folder).
- **The record.** As read in the baseline (on 2026-12-10: epoch 1, record 5; on 2027-01-01: epoch 1, record 9; re-read before starting), confirmed by the owner's browser device `web-4ada7fe842a68a51`. Addresses: 192.168.1.246,
  `blackview`, `blackview.dolphin-economy.ts.net`, 100.67.78.90, `[fd7a:115c:a1e0::942c:bf03]`, 192.168.0.131 and 192.168.2.111, all
  on 7444. CA fingerprint `1A:43:60:FC:…:A0:5F`. No takeover part.
- **The standby.** `agora hub standby list --hub-dir ~/.agora/hub-lan`: "gmktec-ubuntu: allowed (number 1, signed by tui-def032)".
  On gmktec, `agora status` reads "Standby copy: following your Agora; position 400734 committed 1 s ago".
- **Owner terminal keys.** The only one is `tui-def032` on blackview (`agora hub devices` lists one Terminal). gmktec has no
  `~/.agora/tui-device.p8`, and the takeover on gmktec is signed by an owner key on gmktec: section 1.2 makes one.
- **gmktec-ubuntu** (read by gmktec-ubuntu/agent-41):
  - `roles = ["node", "standby"]`, `hub_listen = ""`, `hub_dir = "/home/ersinkoc/.agora/hub"`. That folder does not exist.
  - `agora-node` and `agora-standby` are active user units. **Lingering is off**: when the last login session on gmktec ends, both
    units stop, and after the takeover so would its hub. Section 1.6 turns it on.
  - `trusted-devices.owners` has `tui-def032`.
  - Addresses: Tailscale 100.67.78.89 and fd7a:115c:a1e0::372c:4e34; LAN 192.168.2.84 (enp1s0) and 192.168.0.185 (wlp3s0).
  - ufw is active; whether 7444/tcp and 7446/udp are open could not be read without root.
- **WHITE** (re-read by its agent before the day; recorded 2026-12-10 at 0.3.65): `AGORA_HOME=D:\Codebox\PROJECTS\Agora\.temp_files\lan\home`; its
  `trusted-devices.owners` has `tui-def032`; its record is epoch 1, record 5. Its node runs as the scheduled task `agora-node` with a
  logon trigger, so only while the user is logged in. WHITE sleeps at night: run the drill while it is awake, or count it as a
  machine that follows by file when it wakes.
- **mac** (re-read by its agent before the day; recorded 2026-12-10 at 0.3.65): the running node's `AGORA_HOME=~/.agora-lan`; its `trusted-devices.owners` has
  `tui-def032`; its record is epoch 1, record 5, connected to `wss://blackview:7444`. The node runs under the front door's own
  supervisor (`agora supervise node --handoff`, started with `agora --ui none`), not launchd. Every `agora` command there runs with
  `AGORA_HOME=~/.agora-lan`.
- **aero** (re-read by its agent before the day): check its version, `AGORA_HOME`, `trusted-devices.owners`, and record line.

## 1. Before the drill (the day before, or an hour before)

1. **Versions.** `agora --version` prints the same current release (0.3.114 at `b9e7b98c1`, or newer) on all five. **Stop** if not: update first.
2. **[M] An owner key on gmktec.**
   - On blackview: `agora hub login --hub-dir ~/.agora/hub-lan`. It prints an owner sign-in code.
   - On gmktec: `agora tui --hub blackview:7444 --ca ~/.agora/link/ca.pem --code CODE`, then quit once it shows the hub. Use a name
     in the hub's certificate (`blackview`, as the record lists it); the hub has a screen password, which the terminal asks for
     before it sends the code (t-6158; before that fix every try was refused as a wrong password and the address was locked out).
     Press `v` to read gmktec's terminal fingerprint before quitting with `q`. This writes `~/.agora/tui-device.p8` and registers it under the owner.
   - **Check** on blackview: `agora hub devices --hub-dir ~/.agora/hub-lan` lists "Terminal on gmktec-ubuntu · FP · … · owner". Note
     FP and the device id (`tui-…`).
3. **[M] Every machine trusts that key.** On each of the five, in the home its node uses (mac's, WHITE's, and aero's from section 0):
   `agora wing trust --from-hub` (`agora node trust` still works; compare the fingerprint with FP and answer `y`, or pass `--yes --fingerprint FP` once verified).
   - **Check** on each: `grep -c '^tui-def032 '` and `grep -c '^<gmktec key id> '` on `data/trusted-devices.owners` both print 1.
     gmktec's key signs epoch 2; `tui-def032` signs epoch 3 on the way back.
   - **Stop** if any machine prints 0 for either: it would refuse that epoch's record.
4. **Ports.** **[M]** On gmktec: `sudo ufw allow 7444/tcp` and `sudo ufw allow 7446/udp`. **Check** `sudo ufw status` lists both.
5. **Addresses for the new record.** On gmktec, `tailscale ip` and `ip -br addr` still show section 0's addresses. Each goes to
   `--name` bare (an IPv6 address without brackets); the record keeps at most 8, the `--name` ones first.
6. **[M] Lingering on gmktec:** `sudo loginctl enable-linger ersinkoc`. **Check** `loginctl show-user ersinkoc -p Linger` reads
   `Linger=yes`.
7. **Tell every agent** (on #project, the day before and again 15 minutes before): the drill window, that the mesh drops for a few
   minutes twice (the mesh runs in the hub), and that during the window nobody pushes, takes a lease, runs a release or update step,
   restarts a node, or starts a perf window. Builds may go on.

## 2. The baseline (right before the drill)

Write each into `~/drill-2026-12/<machine>-before.txt`, so section 4 can compare:

1. On every machine: `agora status` (its record line, as read in the baseline) and `agora agent list` (the running agents' ids).
2. On blackview: `agora hub machines --hub-dir ~/.agora/hub-lan` (5 online), `agora hub user list --hub-dir ~/.agora/hub-lan`,
   `agora hub record --hub-dir ~/.agora/hub-lan`.
3. A marker on the board: the coordinator creates a task named "drill marker 2026-12" and holds a lease on `docs/drill-marker`.
4. On gmktec: `agora status` twice, a few seconds apart. **Check** it reads "following" both times, and the committed position moves
   with the hub's writes (or stays while nothing is written). **Stop** if not.

## 3. The takeover (blackview to gmktec, epoch 2)

1. **[M] Stop only the hub on blackview.**
   - Set `roles = ["node"]` in `~/.agora/machine.toml`, so nothing starts the hub again.
   - `systemctl --user disable --now agora-hub`.
   - **Check:** `ss -ltnp | grep 7444` shows nothing, `systemctl --user is-active agora-node` reads `active`, and `agora agent list`
     on blackview still lists the baseline's agents.
   - On a machine that was taken over, `agora` may ask `Stop starting it on this machine? Its data stays. [y/N]` (ADR-0086 Amendment F); because this step removes the role by hand, that question should not appear.
   - From here on the mesh and the window are down until step 4.
2. **[M] Take over, on gmktec:**

   ```
   agora hub takeover --from-standby --listen 0.0.0.0:7444 --name gmktec-ubuntu.dolphin-economy.ts.net --name 100.67.78.89 --name 192.168.2.84 --name 192.168.0.185 --name fd7a:115c:a1e0::372c:4e34
   ```

   - It stops the standby itself and reads the copy again, then shows the lag, "The hub was last heard N s ago", the addresses and the
     new CA fingerprint, and asks for the old hub's name.
   - **Go on only if the lag line reads exactly** "At its last contact with the hub the copy lacked 0 positions of the hub's head, …".
     "Last heard" counts from step 1, so minutes are fine.
   - Check the addresses and the host name. Read all of it, then type `blackview` (a key typed at once is refused as "too soon").
   - **To abort here**, press Enter or type anything else: "Nothing was changed", and the standby starts again. Then section 6.1.
   - Since 0.3.102 (ADR-0086 Amendment F, `takeoverkeep.rs`), after signing the record it asks:
     `Should this machine run your Agora from now on? [y/N]`
     Answer **`y`** to rehearse the real user path: it writes the hub's role, folder, address and names into `machine.toml`, starts the hub,
     and lets this machine's node follow the new record.
   - **Check** after the answer:
     - After **`y` (exit 0):** it prints `This machine runs your Agora now (epoch 2)`, `machine.toml` holds `node` and `hub`, and
       `systemctl --user is-enabled agora-hub` reads `enabled` (always run the Check and Stop in step 3.3 next).
     - After **`n` or no question:** it says the takeover is done and this machine no longer keeps a standby copy; `machine.toml` reads
       `roles = ["node"]` (then do the manual part of step 3.3).
     - After **`y`, exit 1:** the record is already signed — **never repeat the takeover**. (a) If it says "the standby may still start at
       login", run `agora hub standby disable` without `--delete-copy`, then do step 3.3 by hand. (b) If it says "did not start", "could not
       be saved", or "does not follow", run only the part of step 3.3 that the message names.
   - If interrupted at the old-name question, leave the private `0700` attempt folder in place and retry; only if the destination is
     refused as in use, take a fresh `--hub-dir` and keep using it in **every** later step (`hub_dir` in `machine.toml`, the record's
     path, and `export`; see [2026-12-23 rehearsal](2026-12-23-standby-takeover.md#rehearsal-after-the-preparation-changes)).
3. **Start the hub on gmktec as a service (manual part only after `n`, no question, or a `y` that ended with exit 1).**
   - In gmktec's `~/.agora/machine.toml`: `roles = ["node", "hub"]`, `hub_listen = "0.0.0.0:7444"`, and `hub_names` the same names
     as step 2's `--name` values: `hub_names = ["gmktec-ubuntu.dolphin-economy.ts.net", "100.67.78.89", "192.168.2.84",
     "192.168.0.185", "fd7a:115c:a1e0::372c:4e34"]`. The hub makes its certificate from `hub_names`, not from the takeover's `--name`
     values, so without them it would lack the tailnet name the record lists first until step 5. `hub_dir` stays `~/.agora/hub`, the
     folder the takeover wrote.
   - `agora service install`. It says the node already starts at login and registers and starts the hub (`agora-hub`).
   - Then `agora node follow ~/.agora/hub/hub-record-epoch2.bin` on gmktec: its own node still pins the old CA.
   - **Check (ALWAYS, including after `y`):** `ss -ltnp | grep 7444` shows `0.0.0.0:7444`, and `agora hub record` reads epoch 2,
     gmktec's addresses, the new CA fingerprint, and no takeover part.
   - Starting on a folder that holds a `hub-record-epoch*.bin` with a missing or zero-byte `hub.db` refuses to open a listener
     (see [2026-12-23 rehearsal](2026-12-23-standby-takeover.md#rehearsal-after-the-preparation-changes)).
   - **Stop (ALWAYS, section 6.2)** if the hub is not serving 10 minutes after step 2.
4. **The other machines follow.**
   - On the LAN, a node whose hub is away for 60 s asks with `AGORA-FIND1` and follows by itself (less and less often, up to every
     10 minutes).
   - Any machine not on gmktec 3 minutes after step 3: copy `hub-record-epoch2.bin` from gmktec, then `agora node follow FILE` there.
     **[M]** compares the fingerprint (or `--yes --fingerprint FP`). blackview's own node follows the same way.
   - **Check:** `agora hub machines` on gmktec lists 5 online.
   - **Stop** (section 6.2) if a machine refuses the record (`hub-record-untrusted` in `agora doctor`) and section 1.3 cannot be
     finished on it within 10 minutes.
5. **[M] The window.** `agora remote tailscale --serve` on gmktec. Browsers sign in again (a new origin is a new device).

## 4. Checks after the takeover

On gmktec, against section 2's baseline:

1. **Epoch:** `agora hub record` is epoch 2, signed by gmktec's terminal key; `agora status` on every machine shows epoch 2.
2. **Nodes:** `agora hub machines`: 5 online.
3. **Agents kept:** `agora agent list` on every machine lists every baseline agent, none exited. **Stop** at once on any lost agent:
   collect that node's log (`~/.agora/logs/node.log`) before anything else. Agents never depend on the hub, so it is a bug.
4. **Users:** `agora hub user list` equals the baseline.
5. **The board and the lease:** the "drill marker" task is there, and the lease on `docs/drill-marker` is held (leases live in the hub
   database since 0.3.58; no takeover has shown it yet).
6. **The old hub:** `agora status` on blackview follows gmktec, and `ss -ltnp | grep 7444` there shows nothing.
7. **A write for the return:** the coordinator adds a comment to the marker task, so section 5 shows it came back.

Wait 10 minutes with the hub on gmktec and repeat checks 2 and 3 once before going back.

## 5. Back (gmktec to blackview, epoch 3)

As rehearsed on 2026-12-06: by export and `--replace`. Anything written after the export is lost, so the hub is stopped first.

1. **[M] Stop gmktec's hub.**
   - In gmktec's `machine.toml`: `roles = ["node"]`, `hub_listen = ""`.
   - `systemctl --user disable --now agora-hub`.
   - **Check:** `ss -ltnp | grep 7444` shows nothing (in the rehearsal the first stop missed the process). **Stop** until it does.
2. **Export, on gmktec:** `agora hub export ~/hub-epoch2.db`, then copy it to blackview (`scp`).
3. **[M] Take back, on blackview:**

   ```
   agora hub takeover --from ~/hub-epoch2.db --replace --listen 0.0.0.0:7444 --hub-dir ~/.agora/hub-lan --name 192.168.1.246 --name blackview --name blackview.dolphin-economy.ts.net --name 100.67.78.90 --name fd7a:115c:a1e0::942c:bf03 --name 192.168.0.131 --name 192.168.2.111
   ```

   - The old hub's name to type is `gmktec-ubuntu`. The old database stays as `hub.db.before-import-*`.
   - It reuses blackview's CA in that folder, so the record's CA fingerprint is the old `1A:43:60:FC:…:A0:5F`, signed by `tui-def032`.
   - Answer **`y`** to `Should this machine run your Agora from now on? [y/N]`. After **`y` (exit 0)** it prints `This machine runs your
     Agora now (epoch 3)` and turns `agora-hub` back on (`systemctl --user is-enabled agora-hub` reads `enabled`). After **`n`, no
     question, or a `y` that ended with exit 1** (record already signed — never repeat the takeover), run the manual part of step 5.4
     that the message names.
   - A refusal after copying the export leaves it in the hub folder, so a retry of an export takeover needs `--replace` (`t-16074`).
4. **[M] Start blackview's hub (manual part only after `n`, no question, or a `y` that ended with exit 1).**
   - `roles = ["hub", "node"]` back in its `machine.toml`, then `systemctl --user enable --now agora-hub`, and
     `agora node follow ~/.agora/hub-lan/hub-record-epoch3.bin` on blackview.
   - **Check (ALWAYS, including after `y`):** `ss -ltnp | grep 7444` shows `0.0.0.0:7444`, and `agora hub record --hub-dir ~/.agora/hub-lan` reads epoch 3,
     blackview's addresses, the old CA fingerprint, and no takeover part.
5. **The other machines** follow as in section 3.4, with `hub-record-epoch3.bin`.
6. **[M] The window:** `agora remote tailscale --serve` on blackview again. Browsers sign in again.
7. **gmktec as standby again.**
   - Move gmktec's `~/.agora/hub` aside (`mv ~/.agora/hub ~/.agora/hub.drill-epoch2`): enabling the standby refuses a folder in use.
   - On blackview, `agora hub standby list --hub-dir ~/.agora/hub-lan`; if gmktec is not "allowed", **[M]** `agora hub standby allow
     gmktec-ubuntu --hub-dir ~/.agora/hub-lan`.
   - On gmktec: `agora hub standby enable`. It adds the `standby` role to `machine.toml` and registers and starts its service.
     **Check** `agora status` reads "following" with a moving position, as in section 2.4.
   - A machine enrolled or renewed less than an hour before cannot renew at a new hub until that hour ends
     (`docs/backlog/follow-ups.md`); gmktec enrolled long ago.

## 6. Stop points and how to go back from each

1. **Before any record is made** (up to the answer in 3.2). Nothing changed in any record and no epoch was made:
   - **[M]** `roles = ["hub", "node"]` back on blackview and `systemctl --user enable --now agora-hub`.
   - **Check** `agora hub record --hub-dir ~/.agora/hub-lan` is still the baseline record, and gmktec's `agora status` reads
     "following" again (a declined takeover starts its standby again).
2. **After the epoch-2 record is made.** Section 6.1 no longer applies: never start blackview's hub on its epoch-1 folder again, since
   every node that saw epoch 2 refuses it as older, and the hub steps down on proof (`agora hub record` confirms the step-down; keep it off in real recovery).
   - If gmktec's hub serves: finish section 4, then section 5.
   - If it does not: go back by section 5 from step 2. The export reads gmktec's folder without a running hub.
3. **At any point**, an agent that stopped is collected first (its node's log), then the drill goes on or back as above.
4. **Time box.** The window is 60 minutes. At 45 minutes without section 4's checks done, go back by section 5.

## 7. What is lost, and known gaps

- **Writes after the standby's last frame**: usually 0; the question in 3.2 shows the count.
- **Writes after the export**, on the return (none, when the hub is stopped first as in 5.1).
- **Transient hub state:** sign-in codes, pairing sessions, passkey challenges, enrollment codes, mesh messages in flight. Pending
  approvals come back as nodes announce them again.
- **Browser sessions** whose origin changed, twice.
- **The hub token.** `<hub dir>/token` is new on each new hub; scripts that use it need the new one.
- **Members off the LAN** do not hear `AGORA-FIND1` and follow by file (3.4).
