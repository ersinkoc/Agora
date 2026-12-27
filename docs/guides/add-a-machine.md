# Add a machine

Connect a second computer (a laptop, a desktop, a server on your network) to the Agora you already run, so its agents show in the
same window. You need Agora installed on both ([Install Agora and open it](install.md), step 1 only on the new one), and the two
on the same network (your home or office network, or the same Tailscale tailnet).

**Using the desktop app?** [Connect the desktop app](install.md#connect-the-desktop-app) with **Get it from this address**
or paste the certificate printed by `agora hub ca`. Before connecting, compare the fingerprint in the app
with `agora hub fingerprint` on the machine that runs your Agora.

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
The new address takes effect the next time you start Agora. Restart it now with
`agora down`, then `agora`. On Linux with the login service, use `systemctl --user restart agora-hub agora-node` instead.
If the terminal interface opens, press `q` to return to the prompt before running `agora down`.
The local service on that machine can keep running: it follows the new address on your Agora's next start.
**Windows:** allow Agora in the Windows Firewall prompt (private networks). `agora doctor` says whether the firewall lets other
machines in.

A browser page you opened at a `localhost` address stops reaching your Agora after the restart: run `agora web` on this machine
for a sign-in address on the new one (here `https://192.168.2.111:7443/`).
A link-local IPv6 address (one that starts with `fe80:`) can't be opened in a browser: listen on an address your network routes.

## 2. Open your Agora for new machines

**In the window**, choose **Back to Home** if you are in an agent's own view. Open **Machines** on the left and choose
**Add a machine** at the top of the page, then **Allow a new machine to join**. It shows **Open for new machines** and the time left.
To jump to the control, search for **Allow a new machine to join** in the search box. You can open search with ⌘K on a Mac or
Ctrl+K elsewhere.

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
If you opened joining in the window, run `agora pair status` in a terminal on your Agora's machine to see the fingerprint. Answer
`y` on the new machine only if the two fingerprints match exactly. If it says you answered too soon, compare the fingerprints
again before answering. If it finds nothing (some networks do not carry the search), give the address with
`agora join 192.168.2.111:7443`. You will compare the numbers in the next step.

The new machine then shows a number and waits:
```
Number 417-252. Approve this machine on your Agora: your Agora shows the same number. Waiting for the owner...
```

Once the number appears, you have **5 minutes** to compare and approve it. The 10 minutes in step 2 are for
starting a request. If the number expires, start a new request and compare the new numbers.

## 4. Compare the number and approve

On your Agora's machine the same number appears:

- **In the window**, choose **Review** on the request notification or open **Home** or **Machines**. The full card
  shows the new machine's name, system, address and **Number**. If the numbers on the two screens match, choose **Numbers match…**,
  then **Yes, they match**. If they differ, choose **Deny**.
- **In the terminal:** `New machine "laptop" (linux, 192.168.2.50) wants to join. Number 417-252.` and
  `Is it the same number on that machine? Approve it? [y/N]`. Type `y` and Enter only if the numbers are the same. An answer typed
  the moment the question appears is not taken (`That key came too soon after the question to be an answer.`): look at both numbers,
  then answer. It says `Approved. "laptop" is joining.`

The new machine says:
```
Joined. This machine is "laptop". The certificate authority fingerprint for your Agora (SHA-256) is 1A:6E:50:...; the owner can check it with `agora hub fingerprint`.
```
If Agora is not already running on the new machine, it then says:
```
Start this machine with `agora`; it connects to your Agora by itself. The first time, it asks whether to start when you log in, so this machine is back after a restart.
```
If it says nothing more, start it with `agora`.
If Agora is already running and needs a restart for the new connection, it instead says to run `agora down`, then `agora` on that
machine. Answer any browser trust prompt below first, then restart before waiting for the machine to appear online in your Agora's
window. The restart may end agents on machines that cannot keep them running; check
[confinement limits](keep-confined-agents-running.md) before restarting a machine with agents.
If the new machine offers to trust a browser, compare its fingerprint with the one in **Settings** > **Devices and trust**.
Answer `y` only if they match. If no browser has signed in yet, sign in first, then run `agora node trust --from-hub` on the
new machine and compare the fingerprints as described in [Start an agent](add-an-agent.md), step 2.

Your Agora closes itself to new machines after one joins (`Your Agora is closed to new machines again.`); open it again for the next one.

## 5. Start or restart the new machine

On the new machine, follow the instructions printed by `agora join`. If it asks for a restart, run `agora down` first.
Then start Agora once:
```
agora
```
On a new setup, it may ask `Bring agents back by themselves after a restart? [Y/n]` (Enter is yes). It starts the local service.
On a computer with a desktop, it opens your Agora's window through the new machine. In an SSH session or on Linux without a display, it starts the
local service and tells you whether closing the terminal will stop it. Run `agora web` there if you need the browser address.
Use `agora --ui none` from any terminal to start it without opening an interface.

To sign in to that browser window, run `agora hub login` on **your Agora's machine** and enter the code in the browser. Keep the
terminal that opened the window running. Ctrl+C ends the browser connection. If Windows warned that the service depends on this terminal, keep the terminal open.

On systems with login services, it may ask `Start Agora when you log in? [Y/n]`. Enter (yes) brings this machine back after a restart of the
computer. After `n` it runs until you restart the computer. Then run `agora` there to bring it back online.
It asks only once. `agora service install` sets it up later, and
`agora service remove` undoes it. It does not ask when a login service is there already. Run by a script, where no one can answer, it
sets nothing up and says how to. `agora status` and `agora doctor` say when no login service of Agora's own is set up.

In the window, choose **Machines** on the bar on the left: the new machine is in the list, and its own page says **Online**. The page
gives each machine its role: **Hub** on the machine your Agora runs on,
**Machine** on the others, and **Standby** on a machine that keeps a copy of your Agora. Choose **Start an agent here** on its
page, or select it as the **Machine** in **Start an agent**.

**macOS:** the first time, macOS asks whether `agora` may find devices on your local network. Allow it (System Settings > Privacy &
Security > Local Network), or the machine cannot reach your Agora: `agora status` then says the local service is not connected, and why.
`agora join`, `agora node enroll`, `agora tui --hub`, `agora panel` and the desktop app name this permission too when macOS stops them. The desktop
app has a line of its own in that list.

If agents on the new machine will take tasks from a flow, open **Machines**, choose the machine, then open **Permissions** and
**Flow permission**. See [Let a machine take part in a flow](flow-permission.md) to choose which permission it needs and set it locally.

## Remove a machine from the list

If the machine is still running, save your work there first. Stop its local service and agents as in
[Remove Agora](install.md#remove-agora), step 1. Forgetting a machine from the window cannot stop its agents.

In **Machines**, choose the offline machine, then **Updates** → **Forget…**. Check the machine ID in the question,
especially if two machines have the same name. To require a new join code, select **Also refuse it if it connects again**.
Otherwise the machine can come back when it reconnects. Confirm with **Forget** followed by the machine name.
Its history and usage stay.

From a terminal on the hub machine, run `agora hub machines` to check the ID of the offline machine.
Run `agora hub machines forget NAME` with that ID and check the name before confirming. To require a new join,
use `agora hub machines forget NAME --refuse-return` instead. On that machine, `agora status` then reports
`auth.device_revoked` if it tries to reconnect with its old certificate.

## Check the connection from a terminal

On the hub machine, run `agora pair close` when you have finished adding machines. Check with `agora pair status`.
Then run `agora hub machines` to find the new machine's ID and last contact. Use that ID in
`agora hub folders --machine ID` to see which folders the hub knows about there. To see the devices
used to access the hub, run `agora hub devices`.

On the joined machine, `agora panel` opens the hub window through the local service. Leave that terminal open
while you use the window and press Ctrl+C when finished.

### If you already use SSH

On the hub machine, use `agora hub ssh add NAME DESTINATION` with a name for the machine and the destination
you use with SSH. Follow the setup commands it prints. `agora hub ssh` lists these machines and says why one is not
connected: its port is still held there, it refused the sign-in, its SSH key is not known, or it cannot be reached.
After a cut line the tunnel frees its port there by itself within a minute and a half. If the SSH account may run no
command, the machine runs Windows, or your SSH settings share one connection to it (`ControlPath`), it cannot: add `ClientAliveInterval 15` and `ClientAliveCountMax 3` to its
`sshd_config` instead. Keep `agora node stdio` for programs that speak the
local control protocol over standard input and output. It gives the caller local control, so keep it private.

## Check an agent's installed version

As the owner, open **Machines**, choose an **Online** machine, open **Updates** and find **Agent updates**.
Find the agent by name. **Installed version** is the version on that machine. **Installed version unknown**
means the machine could not report a version. The agent may still be installed.

- **Last checked** tells you when the updater looked for a newer version. **Last updated** tells you
  when it last ran an update. When both versions are available, newer builds show the change as
  `previous → current` beside the time.
- **No check recorded** and **No update recorded** mean there is no history for that action.
  **No version check for this agent** means the machine cannot check that agent for updates.
  The list skips agents with no installation or update information to show.
- If the agent supports it, choose **Check for update**, then **Check**. Look for **Up to date** or
  **Version … available**. Checking leaves the installed program unchanged.
- Choose **Update** to run the agent's own updater. A running agent keeps using its current program
  until you restart it. Some agents can report a version without offering an update button.
  Codex skips its startup update prompt in a terminal, so check for updates here.

## Let a machine keep a standby copy

Another machine can take over if you lose the one running your Agora. To give it a copy, first sign in as the owner with
`agora tui` on the machine running your Agora. Then run this in the terminal.
```
agora hub standby allow laptop
```
You see `laptop may now keep a standby copy of your Agora (permission number 1).` `agora hub standby list` shows each machine you
allowed. `agora hub standby withdraw laptop` withdraws permission and the machine deletes its copy. If you remove the device that
signed the permission or the machine that received it, the permission ends and the list shows that. You can allow the machine again
from a device you still have.

Run this on the machine you allowed, after it joins your Agora.
```
agora hub standby enable
```
The machine keeps the copy in its Agora folder (`standby/`) and updates it as your Agora runs. The standby starts with Agora,
including at login if you set that up. The standby copy has no network listener. Use `agora status` to check whether the copy is
following your Agora and how recently it updated.

**Check before you lose the original machine.** A copy that says “following” can still be missing the signed address
needed to take over.

1. On the original machine run `agora hub record`. If it says “No saved address yet”, open `agora web` as the owner.
   In **Confirm your Agora's address**, check the name and addresses and compare the fingerprint with
   `agora hub fingerprint` on that machine. Confirm only if they match. Run `agora hub record` again and look for
   **Saved address** with the correct network address.
2. [Sign in on the joined machine](#sign-in-on-the-joined-machine) as the owner while the original still runs.
   Trust the terminal that will sign the takeover. On each machine that should follow the move, check
   `agora node trust --from-hub` against the signing browser in **Settings** > **Devices and trust** and the
   terminal's fingerprint from `v`. Trust only devices you have verified.
3. On the standby, run `agora status`. This local check also works when your Agora cannot be reached.
   Check for **Saved address** with the same epoch and record number, and
   **Standby copy: following** with a committed position. Check the age of the last commit. An old commit can
   also mean there have been no changes. These checks do not prove that every recent change has reached the copy.

The machine checks your device's signature before deleting its copy after you withdraw permission. If your Agora removes the machine
or refuses it for another reason, the machine keeps the copy and `agora status` and `agora doctor` explain why. Use
`agora hub standby disable` to stop keeping a copy and see where the last copy lives. `agora hub standby disable --delete-copy`
asks you before deleting it.

If you manage the standby process yourself, `agora hub standby run` runs it in the foreground.
Skip this command when the standby service is already running.

### Sign in on the joined machine

The terminal client on this machine signs the takeover. On a freshly joined machine, `agora tui` alone asks where to connect.

1. On the machine running your Agora, run `agora hub login` as the owner. Keep the one-time sign-in code private.
2. On the joined machine, replace HOST:PORT with the address you joined, FILE with its copy of the CA certificate
   (normally `~/.agora/link/ca.pem`) and CODE with that sign-in code. Run
   `agora tui --hub HOST:PORT --ca FILE --code CODE`. Enter the screen password if asked.
3. Press `v` to read this terminal's fingerprint, then `q` to quit. On the same machine, run `agora node trust --from-hub`.
   Compare the fingerprints as in step 4. If the list includes a device you cannot verify, answer `n`. To trust just this
   terminal, replace FINGERPRINT with the value you verified and run `agora node trust --from-hub --yes --fingerprint FINGERPRINT`.

### If you lose the machine running your Agora

On the machine that keeps the copy, from a terminal where you signed in as the owner with `agora tui`:
```
agora hub takeover --from-standby --listen ADDRESS:PORT
```
Use the standby's own network address and port, for example `192.168.2.50:7443`. Keep the old hub off, including
any service that starts it at login. The command shows when the copy last contacted your Agora and how many updates it is known to have missed. It asks before taking
over. The copy may be missing more updates that your Agora saved after they last spoke. If you decline, the machine keeps trying
to follow your Agora.

An unattended takeover (`--yes --old-hub NAME`) requires `--accept-unknown-lag`. The `--max-behind-positions N` option refuses a copy
known to lack more than N positions. If the command has no measurement of how far behind the copy was, it refuses an unattended
takeover and asks you to run it in a terminal. If the command could not measure how far behind the copy was, the activity record says so.

Confirm only if you have lost the machine that ran your Agora. The command warns if that machine still answers.
Type the previous machine's name to confirm. It prepares the replacement and keeps its last standby copy in
`standby/`. If it says the replacement is ready but the standby could not be removed from startup, run
`agora hub standby disable` on the replacement and keep the copy. Start the hub with the command it printed.
Do not repeat a completed takeover. In scripts, exit code 0 means the whole command succeeded. Exit code 1 can
also mean the replacement is ready but cleanup at login failed. Stop and check the output before retrying.
On a joined machine, use `agora hub run --listen ADDRESS:PORT` with the printed address. Keep the terminal open
and run the same command again after a restart. Follow the signed record on the replacement too, as in
[recovery steps 2 and 3](hub-operations.md#recover-from-an-export-after-losing-the-hub).

Other machines that discover the replacement follow it. The command lists any machines that have to join again.
Check `agora status` on each machine for a connection to the replacement and the new epoch. An old browser tab may
stay offline. Open the new address, run `agora hub login` on the replacement and sign in with the code and your
screen password if asked.

If the old computer returns, keep its hub off. If it has already started, run `agora down` there for a manual setup
or stop its login service. Until it receives proof of the takeover it can still serve the old state. Machines that could not connect
or verified the old hub but timed out waiting for its reply retry after about one minute, then two, four and five
minutes between attempts. If they cannot verify the server at the old address, they wait at least an hour. In 0.3.95 and 0.3.96 even a failed connection meant
an hour between attempts. An unreachable machine may never receive the notice. A running
process alone does not tell you whether it still serves requests. On the old computer `agora hub record` says when
it has stepped down and where it kept the previous state.

### Let machines take over by themselves

With two or more machines that keep a standby copy, they can take over without you when the machine running your Agora is lost.
Set it up in the window, or from a terminal on the machine running your Agora where you signed in as the owner with `agora tui`:
```
agora hub record --takeover mac,gmktec --voter white --days 30
```
The machines after `--takeover` may take over, the first one first. The ones after `--voter` only vote: a Windows machine can only
vote for now. The permission lasts the number of days you give, at most 90. The command shows the list and when it ends, and asks
before signing (`--yes` signs without asking). Each machine must have said it takes part since your Agora last started; if one has
not, wait until it connects again. `agora hub record` shows the list in force, and `agora hub record --takeover-off` turns it off.

## If something goes wrong

| You see | Do |
| --- | --- |
| `Error pair.closed: This Agora is not open for new machines right now. On the machine that runs it, run ...` | Open it again (step 2): it stays open 10 minutes and closes after one machine joined |
| `Error pair.expired` or nobody approved in time | Run `agora pair status` on your Agora's machine. If joining is closed, run `agora pair open` there. Run `agora join` again on the new machine and compare the new numbers. |
| `agora join` finds no Agora | Give the address: `agora join 192.168.2.111:7443` (the address and port of your Agora's machine) |
| `agora join` hangs at `Connecting to ...` or cannot connect | Run `agora status` on the first machine. Check that the hub is running and that its address and port match what you typed. If it listens only on this computer, see step 1. Then check the network and firewall. |
| The fingerprint or the number is not the same | Answer no (or **Deny**). Something else answered on your network; join by the address you know is your Agora's |
| `agora join` ends with "Nothing was saved" | Read the preceding message. If the certificate check failed, check the date and time on both machines. If the certificate does not name the address you typed, use the address from `agora pair open` or run `agora --listen ADDRESS:PORT` on the hub machine and restart it as in step 1 |
| Your Agora asks whether to replace a machine of the same name (`A machine named "laptop" has already joined. Replace it?`) | Answer yes only if you are setting up that same computer again; otherwise join with `agora join ADDRESS --id OTHER-NAME` |
| The new machine shows **Offline** | Run `agora status` there to see whether it is running and connected, then run `agora doctor`. On macOS, check the Local Network permission above |
| A machine shows **Needs to join again** | Its certificate expired while it was offline. Run `agora hub code` on the hub machine. On the machine that needs to rejoin, run `agora node enroll --hub wss://HOST:PORT --ca CA_FILE --code CODE --id NAME`. Use the hub address, the local path to its `ca.pem`, the new code and the rejoining machine's existing name. The window shows the filled-in command. The machine reconnects within a minute without restarting and keeps its agents and work |
| `agora status` says your Agora does not accept this machine's certificate | Your Agora can be reached, but the machine has to join again, with the commands in the row above |
| `agora hub standby enable` says this machine runs your Agora itself | Enable the standby on another machine that joined your Agora. It can keep the copy if you lose the original machine |
| `agora status` says your Agora has not served the standby copy | Run `agora hub standby allow NAME` on the machine running your Agora. If the code is `hub.standby_schema`, update Agora on the standby machine |
