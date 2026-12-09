# Add a machine

Connect a second computer (a laptop, a desktop, a server on your network) to the Agora you already run, so its agents show in the
same window. You need Agora installed on both ([Install Agora and open it](install.md), step 1 only on the new one), and the two
on the same network (your home or office network, or the same Tailscale tailnet).

Below, **your Agora's machine** is the computer you set up first (choice 1), and **the new machine** is the one you add.

## 1. Let your Agora's machine listen on your network

If you answered `y` to "Let other machines of yours connect?" during setup, skip this step.

Otherwise your Agora listens on its own computer only. `agora pair open` (next step) says so and lists this computer's addresses:
```
This Agora listens on this computer only (127.0.0.1:7443), so another machine cannot reach it. ... This computer has several
addresses: 192.168.2.111:7443, 192.168.0.131:7443, 100.67.78.90:7443. Run `agora --listen ADDRESS:7443` with the one on that
network, then `agora down` and `agora` ...
```
On your Agora's machine, pick the address on the network the new machine is on (here `192.168.2.111`) and run:
```
agora --listen 192.168.2.111:7443
```
It says `Your Agora will listen on 192.168.2.111:7443 from its next start (`agora down`, then `agora`).` Restart it that way:
`agora down`, then `agora`. On Linux with the login service, use `systemctl --user restart agora-hub agora-node` instead.
The local service on that machine can keep running: it follows the new address on your Agora's next start.
**Windows:** allow Agora in the Windows Firewall prompt (private networks). `agora doctor` says whether the firewall lets other
machines in.

## 2. Open your Agora for new machines

**In the window:** open **My machines**: search for it (the search box at the top, or ⌘K on a Mac, Ctrl+K elsewhere) and choose
**Show my machines**. Choose **Add a machine**, then **Allow a new machine to join**. It says "Open for new machines. It closes in 9
min." (Searching for **Allow a new machine to join** does it in one step.)

**Or in a terminal on your Agora's machine:**
```
agora pair open
```
It says `Your Agora is open for new machines for 10 minutes.`, its fingerprint (`This Agora's fingerprint is 1A6E 5085 6990 583D
1088 4D8A.`), and `Waiting for a machine.` Leave it on screen.

## 3. Join from the new machine

On the new machine, in a terminal:
```
agora join
```
It looks for an open Agora on your network for about three seconds and asks:
```
Found your Agora "desk" at 192.168.2.111:7443. Its fingerprint is 1A6E 5085 6990 583D 1088 4D8A. Compare it with what `agora pair open` shows on your Agora: if it is not exactly the same, answer no. Is it the same?  [y/N]
```
Answer `y` only if it is exactly the fingerprint your Agora's machine shows. If it finds nothing (some networks do not carry the
search), give the address: `agora join 192.168.2.111:7443`.

The new machine then shows a number and waits:
```
Number 417-252. Approve this machine on your Agora: your Agora shows the same number. Waiting for the owner...
```

## 4. Compare the number and approve

On your Agora's machine the same number appears:

- **In the window:** in **My machines**, a line "laptop wants to join" with **Review and decide**. Choose it: "A new
  machine wants to join" shows its name, system, address and **Number**. Compare the number with the new machine's, choose **Numbers
  match…**, then **Yes, the numbers match**. Anything else: **Deny**.
- **In the terminal:** `New machine "laptop" (linux, 192.168.2.50) wants to join. Number 417-252.` and
  `Is it the same number on that machine? Approve it? [y/N]`. Type `y` and Enter only if the numbers are the same. An answer typed
  the moment the question appears is not taken (`That key came too soon after the question to be an answer.`): look at both numbers,
  then answer. It says `Approved. "laptop" is joining.`

The new machine says:
```
Joined. This machine is "laptop". The certificate authority fingerprint for your Agora (SHA-256) is 1A:6E:50:...; the owner can check it with `agora hub fingerprint`.
Start this machine with `agora`; it connects to your Agora by itself.
```
It then offers to trust your browsers (as in [Start an agent](add-an-agent.md), step 2): compare each fingerprint with **Settings** >
**Devices and trust** in the window and answer `y`. You can also do this later with `agora node trust --from-hub` on the new machine.

Your Agora closes itself to new machines after one joins (`Your Agora is closed to new machines again.`); open it again for the next one.

## 5. Start the new machine

On the new machine:
```
agora
```
It asks `Bring agents back by themselves after a restart? [Y/n]` (Enter is yes) and starts the node using that choice. Then it opens
your Agora's window in the browser through this machine. To sign in there, run `agora hub login` on **your Agora's machine** and enter
the code it prints in the window on the new machine. Keep this terminal open while using that window; Ctrl+C closes its connection,
while Agora itself keeps running. On a machine with no screen, `agora --ui none` starts it without opening anything and says
`Agora is running on this machine.`

It does not ask about starting at login on a joined machine: run `agora service install` for that.

In the window, the new machine appears on the left under **Machines** with a green dot, and in **My machines** with a green
**Online**. The **Machines** page (on the bar on the left) gives each machine its role: **Hub** on the machine your Agora runs on,
**Machine** on the others, and **Standby** on one that keeps a copy to take over if the hub stops (below). Start an agent there with **Start an agent here** on its card in **My machines**, or choose it as the **Machine** in
**Start an agent**.

**macOS:** the first time, macOS asks whether `agora` may find devices on your local network. Allow it (System Settings > Privacy &
Security > Local Network), or the machine cannot reach your Agora: `agora status` then says the local service is not connected, and why.

## Let a machine keep a copy of the hub

Later, another machine of yours will be able to take over as the hub if this one is lost. For that it keeps a copy of the hub, and only
when you allow it. On the hub's machine, from a terminal where you signed in as the owner with `agora tui`:
```
agora hub standby allow laptop
```
You see `laptop may now keep a standby copy of the hub (permission number 1).` `agora hub standby list` shows each machine you allowed;
`agora hub standby withdraw laptop` takes it back, and the machine deletes its copy. The permission holds only while the device that
signed it is still one of yours: if you remove that device (or the machine), the permission ends and `list` says so; allow the machine
again from a device you still have.

Then, on the machine you allowed (it joined this hub with `agora join`):
```
agora hub standby enable
```
It keeps the copy in its Agora folder (`standby/`), seconds behind the hub, and starts it with Agora (also at login when Agora starts
there at login). It listens on nothing. `agora status` says how it follows (`Standby copy: following the hub; …`), or why not.

So that this machine can take over later, sign in there once as the owner with `agora tui` while the hub runs, and trust your devices
on it with `agora node trust --from-hub` (step 4); a takeover is signed by your device on this machine.

It deletes the copy only when you withdraw the permission (signed by your device, which the machine checks itself). When the hub says
the machine was removed, or refuses it for another reason, the copy is kept and `agora status` and `agora doctor` say so; remove it by
hand if it should go. `agora hub standby disable` stops keeping a copy and keeps the last one (it says where);
`agora hub standby disable --delete-copy` deletes it after asking.

### If the hub's machine is lost

On the machine that keeps the copy, from a terminal where you signed in as the owner with `agora tui`:
```
agora hub takeover --from-standby
```
It says how many positions the copy at least lacked at its last contact with the hub and when it last heard the hub, and asks before
it takes over (declined, the machine is as it was and keeps following). How far behind the copy really is cannot be proven: the copy
knows the hub's newest position only from when it last connected, and what the hub stored after that is not known. So run it in a
terminal. An unattended takeover (`--yes --old-hub NAME`) goes ahead only with `--accept-unknown-lag`, which says you accept that;
`--max-behind-positions N` only refuses a copy known to lack more than N positions, and never proves the copy lacks fewer. Without
any lag known at all, for example when this machine restarted after the hub was lost, an unattended takeover is refused. The
takeover's audit records that the lag was not known. Answer yes only if the hub's machine is really lost: it warns when the old hub still answers. Then this machine is the hub;
it no longer keeps a standby copy and keeps the last one in `standby/`. The other machines follow it: some may have to join again, the
takeover lists them. If the old hub comes back later, it stops serving when it learns of the new one.

## If something goes wrong

| You see | Do |
| --- | --- |
| `Error pair.closed: This Agora is not open for new machines right now.` | Open it again (step 2): it stays open 10 minutes and closes after one machine joined |
| `agora join` finds no Agora | Give the address: `agora join 192.168.2.111:7443` (the address and port of your Agora's machine) |
| `agora join` hangs at `Connecting to ...` or cannot connect | Your Agora listens on its own computer only (step 1), a firewall blocks the port, or the two machines are on different networks |
| The fingerprint or the number is not the same | Answer no (or **Deny**). Something else answered on your network; join by the address you know is your Agora's |
| `agora join` ends with "Nothing was saved" | It says why before that. Most often your Agora's certificate does not name the address you typed: join with the address `agora pair open` tells you to use, or start your Agora on that address with `agora --listen` (step 1) |
| Your Agora asks whether to replace a machine of the same name (`A machine named "laptop" has already joined. Replace it?`) | Answer yes only if you are setting up that same computer again; otherwise join with `agora join ADDRESS --id OTHER-NAME` |
| The new machine shows **Offline** | On it: `agora status` (is the node running and connected?), then `agora doctor`. On macOS, check the Local Network permission above |
| `agora hub standby enable` says this machine runs the hub itself | Enable the standby on another machine that joined the hub: a standby of the hub's own machine would be lost with it |
| `agora status` says the hub has not served the standby copy | Allow the machine on the hub (`agora hub standby allow NAME`); with `hub.standby_schema`, update Agora on this machine |
