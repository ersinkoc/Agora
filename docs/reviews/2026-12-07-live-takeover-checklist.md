# Live hub takeover and back: checklist (ADR-0086 Amendment E answer 1, t-3558)

> **Superseded** by [the takeover drill runbook of 2026-12-10](2026-12-10-takeover-drill-runbook.md): this checklist never ran, and
> since it was written the takeover stops the standby itself and the machines' services changed.

Date: 2026-12-06, for the run on 2026-12-07 right after 0.3.58. Author: blackview/agent-188, for agent-191 and the maintainer.
Source: the rehearsal of 2026-12-06 on blackview. It ran the installed 0.3.57 binary in three scratch homes: a takeover from a
standby at epoch 2, and back by export and `--replace` at epoch 3. Both sides' writes came through, and the old hub stepped down on
proof.

The rehearsal did not cover two things:
- finding the hub with `AGORA-FIND1` on the LAN (the live hub held UDP 7446, so every node followed by file);
- the "back by standby" variant (section 6).

**[M]** marks a step only the maintainer can do: it needs an owner key, an answer at the terminal, or the machine's service unit. Every
other step is mechanical and anyone at the machine can run it.

## 0. Where things stand (read 2026-12-06 on blackview, 0.3.57)

- **The live hub.** blackview. Its folder is `~/.agora/hub-lan`, not the default, so pass `--hub-dir ~/.agora/hub-lan` to every hub
  command on blackview.
  - `machine.toml`: `roles = ["hub","node"]`, `hub_listen = "0.0.0.0:7444"`.
  - It runs as the `agora` service. `KillMode=process` keeps held agents through a node restart.
- **The record.** Epoch 1, record 3, confirmed by the owner's browser device `web-e66767d9312346ca`. Its addresses are 192.168.1.246,
  `blackview`, `blackview.dolphin-economy.ts.net`, 100.67.78.90, `[fd7a:115c:a1e0::942c:bf03]`, 192.168.0.131 and 192.168.2.111, all
  on 7444. CA fingerprint `1A:43:60:FC:…:A0:5F`.
- **The standby.** `agora hub standby list --hub-dir ~/.agora/hub-lan` says: "gmktec-ubuntu: allowed (number 1, signed by tui-def032)".
  agent-191 reports it following at 0 s behind.
- **Owner terminal keys.** The only one is `tui-def032` on blackview (`~/.agora/tui-device.p8`). gmktec has no terminal key yet. The
  takeover on gmktec is signed by an owner key on gmktec, so section 1 makes one.
- **Machines online.** blackview, gmktec-ubuntu, mac, WHITE.
- **gmktec-ubuntu** (read 2026-12-06 by gmktec-ubuntu/agent-25, through agent-191):
  - **Version and keys.** It runs 0.3.57. There is no `~/.agora/tui-device.p8` yet. `trusted-devices` and
    `trusted-devices.owners` list the same 12 ids, `tui-def032` among them.
  - **`machine.toml`:**
    - `roles = ["node", "standby"]`, `hub_listen = ""`, `hub_names = []`;
    - `hub_dir = "/home/ersinkoc/.agora/hub"`. That folder does not exist: an older one was moved to `hub.stale-20261204`.
    - Its link is `wss://blackview:7444`.
    - A copy is kept as `machine.toml.before-standby-20261206`.
  - **Processes.**
    - The node and the standby both run outside their user units, through `agora supervise … --handoff`: `agora node run --resume
      auto` and `agora hub standby run`.
    - The `agora-node` unit is `KillMode=process` and `Restart=on-failure`, enabled but inactive.
    - The `agora-standby` unit is `KillMode=control-group`, enabled at login, also inactive.
    - Lingering is not enabled, so after a reboot nothing of Agora starts until someone logs in.
  - **Addresses.**
    - Tailscale: 100.67.78.89 and fd7a:115c:a1e0::372c:4e34.
    - LAN: 192.168.2.84 (enp1s0) and 192.168.0.185 (wlp3s0), plus global IPv6 on both.
    - Docker bridges use 172.17 to 172.27.
  - **Ports.** Nothing listens on TCP 7444 or UDP 7446. ufw is active, and changing its rules needs root.

## 1. Before the takeover

1. **Version.** Every machine runs 0.3.58. Check with `agora --version`.
   - Check `agora hub takeover --help` on gmktec for the flags used below. The rehearsal used 0.3.57's.
2. **[M] An owner key on gmktec.**
   - On blackview: `agora hub login --hub-dir ~/.agora/hub-lan`. It prints an owner sign-in code.
   - On gmktec: `agora tui --hub blackview.dolphin-economy.ts.net:7444 --ca ~/.agora/link/ca.pem --code CODE`. Quit once it shows
     the hub. This writes gmktec's `~/.agora/tui-device.p8` and registers the key under the owner.
   - Check on blackview: `agora hub devices --hub-dir ~/.agora/hub-lan` lists "Terminal on gmktec-ubuntu · FP · owner". Note FP.
3. **[M] Every machine trusts that key.** On blackview, gmktec, mac and WHITE, run `agora node trust --from-hub`. Compare the
   fingerprint with FP and answer `y`.
   - A machine that skips this refuses the epoch-2 record. `agora doctor` then shows `hub-record-untrusted`.
   - Check on each machine that both owner terminal keys are among its owner keys. Run `grep -c '^tui-def032 '` and
     `grep -c '^<gmktec key id> '` on `~/.agora/data/trusted-devices.owners` (on WHITE, the `data` folder of its Agora home). Each
     must print 1.
     - gmktec's key signs epoch 2.
     - `tui-def032` signs epoch 3 on the way back. A machine without it would refuse epoch 3, mid-return.
     - Read on 2026-12-06: all four have `tui-def032`, so the return at epoch 3 needs no trust step. Only gmktec's new key needs
       `node trust --from-hub`, on all four.
     - mac's and WHITE's nodes run from other homes than `~/.agora`, so run the trust step and the checks there:
       - mac: `AGORA_HOME=~/.agora-lan`. Its `data` holds `tui-def032` in both files, and its record is epoch 1, record 3. The old
         `~/.agora` from 2026-11-15 is not in use.
       - WHITE: `AGORA_HOME=D:\Codebox\PROJECTS\Agora\.temp_files\lan\home`.
       - Before any `agora` command there, including `node trust` and `node follow`, check that the shell's `AGORA_HOME` is that home.
4. **The standby is running.** On gmktec, `agora status` says "Standby copy: following the hub; position N committed".
5. **Addresses for the new record.**
   - Check that gmktec's addresses are still the ones in section 0 (`tailscale ip`, `ip -br addr`).
   - Give each to `--name` bare: an IPv6 address without brackets. The record adds the brackets and the port itself.
   - The record keeps at most 8 addresses. The `--name` ones come first, so section 2.2 names the ones that matter.
6. **[M] Ports.** On gmktec, run `sudo ufw allow 7444/tcp` and `sudo ufw allow 7446/udp`.
7. **Before state** (to compare in section 3). Note:
   - `agora hub machines` (4 online);
   - `agora hub user list`;
   - the running agents in the window;
   - one task on the board and one held lease.

## 2. The takeover (blackview to gmktec, epoch 2)

0. **The lag gate, last thing before the hub stops.** On gmktec, run `agora status` twice, a few seconds apart. Go on only if it says
   "following the hub" both times and the committed position moves with the hub's writes, or stays put while nothing is written.
1. **[M] Stop only the hub on blackview.** A killed hub is restarted by the service, so:
   - set `roles = ["node"]` in blackview's `machine.toml`;
   - run `agora down`, then `agora up`.

   The node and its held agents keep running. Check that `ss -ltnp | grep 7444` on blackview shows nothing.
2. **[M] Take over, on gmktec.** Run:

   ```
   agora hub takeover --from-standby --listen 0.0.0.0:7444 --name gmktec-ubuntu.dolphin-economy.ts.net --name 100.67.78.89 --name 192.168.2.84 --name 192.168.0.185 --name fd7a:115c:a1e0::372c:4e34
   ```

   - Without `--name`, the record holds only `gmktec-ubuntu:7444`.
   - It shows the lag, "The hub was last heard N s ago", the addresses and the new CA fingerprint, then asks for the old hub's name.
   - **Go on only if the lag line reads exactly** "At its last contact with the hub the copy lacked 0 positions of the hub's head,
     which came with its last data … s ago."
     - Do not go on if it says "lacked at least", or "How far behind the copy was … is not known".
     - "Last heard" counts from when blackview's hub stopped in step 1. It may be minutes, and that is not a reason to stop.
   - Check that the addresses are the ones of section 1.5, and the host name.
   - **To go on**, read all of it, then type `blackview`. A key typed within a moment of the question is refused as "too soon".
   - **To abort**, press Enter, or type anything other than `blackview`.
     - It says "Nothing was changed." No record and no epoch were made.
     - Then follow section 8's abort.
     - Decline only to abort. A decline restarts the standby, and with the hub gone, a second try would show the lag as "not known".
3. **[M] Start the hub on gmktec**, as the rehearsal did. Leave gmktec's node alone: it runs outside its unit (section 0).
   - In a `tmux` (or `screen`) session, so it outlives the terminal: `agora hub run --listen 0.0.0.0:7444`.
     - The default hub folder is `~/.agora/hub`, the one the takeover wrote.
     - Check `ss -ltnp | grep 7444` shows `0.0.0.0:7444`.
   - Set gmktec's `roles = ["node", "hub"]` and `hub_listen = "0.0.0.0:7444"`. Its standby is gone after the takeover ("This machine
     no longer keeps a standby copy: it is the hub now.").
   - Run `systemctl --user disable agora-standby`, so a login does not start a standby on the hub's own machine. Section 4.8 enables
     it again.
   - Then run `agora node follow ~/.agora/hub/hub-record-epoch2.bin` on gmktec too. Its own node still pins the old CA; the takeover's
     success text says so.
4. **The other machines.**
   - On the LAN, a node whose hub is away for 60 s asks with `AGORA-FIND1` and follows the new hub by itself. It tries less and less
     often, up to every 10 minutes.
   - Tailscale-only machines, and any machine still on blackview after 2 minutes: copy `hub-record-epoch2.bin` from gmktec, then run
     `agora node follow FILE`. Compare the fingerprint, or pass `--yes --fingerprint FP`.
     - **[M]** answers the fingerprint question.
     - The running node reconnects at its next try, without a restart. It keeps its old-CA certificate, which stays valid for 90 days.
   - blackview's own node follows the same way.
5. **[M] The window.**
   - Run `agora remote tailscale --serve` on gmktec. The window's address becomes gmktec's.
   - Browsers sign in again: a new origin is a new device, and passkeys are per host.
   - `agora panel` users keep their 127.0.0.1 origin.

## 3. Check after the takeover

On gmktec:
1. `agora hub record`: epoch 2, the gmktec addresses, the new CA fingerprint, signed by gmktec's terminal key.
2. `agora hub machines`: all 4 online.
3. `agora hub user list`: the same as before.
4. In the window, the agents noted in section 1.7 still run, and the board task is there. Check the lease too. In the rehearsal,
   0.3.57 lost leases. 0.3.58 stores them in the hub's database (eca569e8e), but no takeover has tested that yet.
5. On blackview: `agora status` follows gmktec and is not fenced.
6. Write one thing through the new hub, such as a task, so the return can show it came back.

## 4. Back (gmktec to blackview, epoch 3), as rehearsed

1. **[M] Stop gmktec's hub first.**
   - Stop `agora hub run` in its `tmux` session (Ctrl-C).
   - Set gmktec's `roles = ["node"]` and `hub_listen = ""`.
   - Check that `ss -ltnp | grep 7444` shows nothing. gmktec's node keeps running.
   - Anything written after the export is lost.
   - In the rehearsal the first stop missed the process, so the export came from a running hub. Check the port before exporting.
2. **Export, on gmktec.** Run `agora hub export ~/hub-epoch2.db`, then copy the file to blackview.
3. **[M] Take back, on blackview.** Run:

   ```
   agora hub takeover --from ~/hub-epoch2.db --replace --listen 0.0.0.0:7444 --hub-dir ~/.agora/hub-lan --name 192.168.1.246 --name blackview --name blackview.dolphin-economy.ts.net --name 100.67.78.90 --name fd7a:115c:a1e0::942c:bf03 --name 192.168.0.131 --name 192.168.2.111
   ```

   - The old hub's name to type is `gmktec-ubuntu`.
   - The old db is kept as `hub.db.before-import-*`.
   - It reuses blackview's own CA in that folder, so the record's CA fingerprint is blackview's old one.
   - It is signed with `tui-def032`, which every machine trusts.
4. **[M] Roles.** Set blackview's `roles = ["hub","node"]` back, then run `agora down` and `agora up`. Then run
   `agora node follow ~/.agora/hub-lan/hub-record-epoch3.bin` on blackview.
5. **The other machines.** Same as section 2.4, with `hub-record-epoch3.bin`.
6. **The old hub stays stopped.** gmktec's hub was stopped in step 1, and its roles no longer name it. If it is ever started again on
   that folder, the first node that shows it the epoch-3 record makes it step down for good. It keeps `superseded-3.db` and serves
   nobody.
7. **[M] The window.** Run `agora remote tailscale --serve` on blackview again. Browsers sign in again.
8. **gmktec as standby again.**
   - Move gmktec's `~/.agora/hub` aside; `--from-standby` and `standby enable` refuse a folder in use.
   - On blackview: `agora hub standby list --hub-dir ~/.agora/hub-lan`. If gmktec is not listed as allowed, **[M]** run
     `agora hub standby allow gmktec-ubuntu --hub-dir ~/.agora/hub-lan`.
   - Then, on gmktec, run `systemctl --user enable agora-standby` (disabled in section 2.3) and `agora hub standby enable`. Set its roles
     back to `["node", "standby"]`.
   - See the renewal note in section 7.

## 5. Check after the return

Repeat section 3 on blackview:
- epoch 3 and blackview's old CA fingerprint;
- 4 online;
- the users;
- the agents;
- the task written in section 3.6 is there.

`agora status` on gmktec is the node only, following blackview.

## 6. Not rehearsed: back by standby (better RPO)

Instead of section 4, make blackview gmktec's standby:
1. move `~/.agora/hub-lan` aside;
2. allow and enable the standby;
3. take over with `--from-standby` on blackview.

This loses nothing written after an export, but it was not rehearsed. Use section 4 unless the maintainer chooses this.

## 7. What is lost, and known gaps

- **Writes after the standby's last frame.** Usually 0; the takeover's question shows the count.
- **A gmktec reboot while it is the hub.** Nothing restarts the hub until someone logs in and starts it again, because lingering is
  off and the hub runs in `tmux`. Nodes and agents carry on meanwhile.
- **Writes after the export**, on the return.
- **Transient hub state:** sign-in codes, pairing sessions, passkey challenges and enrollment codes. Pending approvals come back as nodes
  announce them again.
- **Browser sessions** whose origin changed.
- **The hub token.** `<hub dir>/token` is new on each new hub; an export never carries it. Scripts that use it need the new one.
- **Renewal within an hour** (`docs/backlog/follow-ups.md`). A machine enrolled or renewed less than an hour before a takeover cannot
  renew at the new hub until that hour ends, so its standby cannot follow there. All four machines enrolled long ago.

## 8. Stop points

**Before any record is made** (sections 1 to 2.2), stop at once if:
- section 1.3's checks do not all print 1;
- section 2.0 does not show the standby following;
- section 2.2's lag line is not the exact "lacked 0 positions" one.

**The abort, before any record** (also after declining at 2.2). Nothing changed in any record and no epoch was made, so:
1. **[M]** set blackview's `roles = ["hub","node"]` back;
2. run `agora down` and `agora up`;
3. check `agora hub record --hub-dir ~/.agora/hub-lan`: still epoch 1, record 3;
4. gmktec's standby finds blackview's hub again by itself. Check `agora status` on gmktec.

**After the record of epoch 2 is made** (section 2.2 answered), the abort above no longer applies. Go on to section 3. If anything
there is wrong, run section 4: blackview's history then continues at epoch 3. If a machine refuses the record
(`hub-record-untrusted`), finish section 1.3 on it and run `node follow` again.

**At any point**, if an agent stopped, collect its node's log before anything else. Agents never depend on the hub (the node keeps
them), so a stopped agent is a bug.

Never restart blackview's old hub on its epoch-1 folder as it is: every node that saw epoch 2 refuses it as older.
