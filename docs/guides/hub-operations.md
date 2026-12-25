# Back up and manage your hub

Run these commands as the owner on the machine that runs the hub. Begin with `agora status` to check
which services are running. If you use a custom hub folder, pass the same `--hub-dir DIR` to each hub
command. Replace FILE and DIR with your own paths. Quote paths that contain spaces.

In Windows PowerShell, use the actual hub folder named by `hub_dir` in `machine.toml`. For the default,
[find the settings folder](install.md#find-your-settings-in-powershell), then check the hub's public certificate path.

**Plan for losing the hub's computer before it happens.** A database backup can recover its data on a new computer with
`agora hub import`, but without the old certificate authority every machine must join again. To let machines follow a
replacement without joining again, set up a [standby copy](add-a-machine.md#if-you-lose-the-machine-running-your-agora),
or keep a current export and an already joined machine where you signed in as the owner and trusted its terminal.
Check `agora hub record` while the hub still runs: a takeover needs a saved address. If it says there is none, make
the hub [reachable on your network](remote-hub.md), then open your Agora's window as the owner and confirm its address
before you need the copy. A hub listening only on loopback offers no address card.

```powershell
$hubDir = Join-Path $agoraHome 'hub'
agora hub ca path --hub-dir $hubDir
```

PowerShell passes `$hubDir` as one argument even when it contains spaces. For a literal path, use quotes,
for example `agora hub ca path --hub-dir 'D:\Team files\hub'`.

## Update the hub

Make a backup as in step 1 below. Run `agora update --check` on the hub machine. To update, run `agora update`
on that machine first, then on the connected machines. `agora --version` shows the installed version.
`agora status` shows the versions still running. If a service still runs the old version,
[restart it](install.md#every-day) and check `agora status` again.

## Restore an earlier database on the same machine

1. While the hub is running, run `agora hub backup` and save the path it prints. The hub keeps the newest
   seven backups it names itself by default. For a copy you keep yourself, use `agora hub backup FILE` with
   a new filename, such as `my-hub-before-move.db`; do not use Agora's automatic `hub-<timestamp>.db` name form.
   Automatic clean-up counts only files with that timestamp form, and leaves differently named copies in the same folder alone.
   Keep the copy private: it holds the whole hub database, including history, approvals, audit records,
   sign-in sessions and pending one-time code hashes, password and metrics-token hashes, and settings. The database
   backup leaves out separate files such as the certificate authority's private key.
   For a backup made by Agora 0.3.95 or earlier on Linux or macOS, check its permissions with `ls -l FILE`; if anyone
   besides you can read it, run `chmod 600 FILE` before moving or sharing it.
   Restore only a file you kept yourself: Agora checks that it is a readable database, but cannot notice every change
   made to a valid database file.
2. When you need to restore, keep a separate copy of the current state first. Stop the hub using its
   service manager, or use `agora down` if you started Agora yourself. Check with `agora status`.
3. Run `agora hub restore FILE` with the backup you chose. The previous database stays beside the restored
   database under the name it prints (`hub.db.before-restore`, then `-2`, `-3`: an earlier one is never replaced, each
   takes as much room as the database had, so delete those you no longer need). Changes since the backup may be lost.
4. Start the hub the same way you normally do. Run `agora doctor` and check `agora hub machines`
   as the machines reconnect.

## Move the database to a new machine

For a planned move, run `agora hub export FILE` on the running hub. Keep the export private because it
contains history and sign-in data. Stop the old hub before switching over. On the destination, with the
hub stopped, run `agora hub import FILE --hub-dir DIR` into a fresh hub folder.

The export leaves out the certificate authority's private key. Before the first start, follow the
[certificate transfer instructions](../design/backup-restore.md) if you need to preserve the existing
machines' trust. With a new certificate authority, plan to [join the machines again](add-a-machine.md).

**A machine that joins an Agora with another certificate authority starts a clean activity record**, also when it is your own hub set up
anew. That Agora sees what is true at that moment (projects, running agents and those you can resume, requests that wait, open cards of a
board kept on the machine) and what happens from then on. No agent stops. The earlier activity record stays on the machine, in
`data/events/` in the Agora folder; `agora doctor` names each kept file with its size, and only you delete it. Coming back to the first
Agora does not send it later. A takeover you signed goes on with the same record, and so does a hub moved with its own certificate files.

**If you import before setup**, even into the default hub folder, `agora` leaves the database alone.
It treats the hub as one you started by hand. Run `agora hub run --listen ADDRESS:PORT --hub-dir DIR`
with the imported folder and an address your machines can reach. Keep that terminal open. In a second terminal,
check `agora hub machines --hub-dir DIR`. Importing does not create `machine.toml`.

**To use plain `agora` on a new machine with its own certificate authority**, set it up **before** importing.

1. Run `agora`, choose 1 and start on this computer only. Check `agora status`. Back up this new hub with
   `agora hub backup FILE`, using a different file from the export. Run `agora down` and check that both services stopped.
2. Check the destination folder again. Only on this new setup, run `agora hub import EXPORT --hub-dir DIR --replace`
   with the export and this setup's hub folder. This sets the new database aside and keeps this computer's certificate authority.
3. Run `agora`. If it reports that the machine did not connect within 20 seconds, check `agora status`.
   If the imported hub is running but its own local service is disconnected, verify the imported machine names with
   `agora hub machines`. The local service can still have the link it got before import.
4. If the local service is already connected, skip this step. If the hub refused this machine, check with the owner.
   To replace a pre-import link on this new computer, run `agora pair open`. In another terminal on the **same computer**,
   run `agora join 127.0.0.1:7443 --id NEW-NAME --replace` using the port shown by `agora status` and an unused machine ID.
   [Compare the numbers](add-a-machine.md#4-compare-the-number-and-approve) before approving. Then run `agora down`,
   `agora` and `agora status`. Check that the local service is connected. [Set the network address](add-a-machine.md#1-let-your-agoras-machine-listen-on-your-network)
   before joining other machines again.

## Recover from a database backup after losing the hub's computer

If you kept the original `ca.pem` and `ca.key` files too, put both into a fresh hub folder before running
`agora hub restore FILE --hub-dir DIR`. Carry those files by hand as in the
[certificate transfer instructions](../design/backup-restore.md); this keeps the machines' certificate trust.
Start the restored hub at its old address if you can. At a new address, arrange for the machines to follow it.
In a scratch restore with the original authority and the same address, a running node reconnected without a restart,
and its running fake agent stayed active.

If the old computer and its certificate authority files are gone, a database backup still holds your Agora's data.
Make sure the old hub is out of service. On the replacement, run `agora hub import FILE --hub-dir DIR` into a fresh hub
folder, then start the hub at an address your machines can reach. The command says that a new certificate authority
will be made. Compare its fingerprint with `agora hub fingerprint`, sign in again, and
[join every machine again](add-a-machine.md). A running node keeps its agents while the hub is away. Check whether each
joined machine comes online. When the replacement has a new address and certificate authority, a node already running
on the machine may keep dialing the old address after joining. On that machine run `agora down`, then `agora` to use
the new link; if a login service runs the node, restart that service instead. In a scratch recovery, the same fake
agent stayed running through this restart and the node came online. Check the
[confinement limits](keep-confined-agents-running.md) for your agents. Changes made after the backup may be missing from the
database until the machines resend what they kept.
The old browser certificate trust does not cover the new authority: verify the new fingerprint before signing in.
Before joining a machine to someone else's Agora, know that it brings its kept activity history with it.
That history can include project and folder names, task and message text, and approval details.
After import, check `agora hub standby list` and `agora status` on the standby machine; allow and enable its copy again
if it is not following. Confirm the new reachable address as the owner and check `agora hub record` before relying on
a later takeover.

## Recover from an export after losing the hub

If you have a [standby copy](add-a-machine.md#if-you-lose-the-machine-running-your-agora), start there.
Otherwise, use a recent export that contains a signed hub record. Choose a joined machine where you
already [signed in as the owner and trusted the terminal](add-a-machine.md#sign-in-on-the-joined-machine)
while the original hub was running.

1. Make sure the old hub is out of service. On the replacement machine, with its hub stopped, run
   `agora hub takeover --from FILE --listen ADDRESS:PORT` using the export and an address the other machines
   can reach. Check the old hub's name, the export date, the new addresses and the list of machines
   that would have to join again before confirming.
   Then it asks whether this machine should run your Agora from now on. `y` saves that, starts the hub, and
   makes this machine follow the record: go on with step 3. Enter is no.
2. Keep the signed record file the takeover produces. If you answered no, start
   the hub with `agora hub run --listen ADDRESS:PORT` using the address from step 1. Keep that terminal
   open. Closing it stops the hub. After a restart, run the same command again. If you used a custom
   folder, include the same `--hub-dir DIR` each time. Use `agora` alone only if the machine is already
   configured to run the hub from that folder on that address. Neither `--listen` alone nor
   `agora service install` adds a hub role to a joined machine.
3. In another terminal on the replacement machine, run `agora hub fingerprint`. Run `agora node follow FILE`
   with the **record file** on the replacement itself and on any machine that cannot discover it.
   Compare the fingerprint with the one from the replacement hub before confirming. If the local service
   is stopped, start it with `agora --ui none`. Check the connection with `agora status`.

When the old machine comes back and follows the new hub, `agora` there asks once whether to stop starting the old
hub on it. `y` takes that out of its settings; its data stays. Either way the old hub serves nothing.

### If only an export from before the last takeover is left

A takeover from such an export is not followed by machines that already follow the newer hub. The command says so and, with `--yes`,
refuses. Use an export of the newer hub if there is one. If that hub is lost for good:

1. Run the takeover above at a terminal, with `--hub-dir FIRST` and an empty folder, and confirm it. Do not start this hub:
   machines that follow the lost one refuse it.
2. Run `agora hub export NEWFILE --hub-dir FIRST`.
3. Run `agora hub takeover --from NEWFILE --listen ADDRESS:PORT --hub-dir SECOND` with another empty folder. Type the name it asks for,
   which is now this machine's own.
4. Start the hub with `agora hub run --listen ADDRESS:PORT --hub-dir SECOND`. Check its fingerprint with
   `agora hub fingerprint --hub-dir SECOND` and follow its record file on each machine as in step 3 above.
5. Every machine then has to [join again](add-a-machine.md) with a new code. Changes after the old export are lost.

## Check hub settings from a terminal

Use these checks before changing a setting. For example, if the window shows an installed plugin
but the gallery looks empty, check both the installed list and the community catalog setting.

| What you want to check | Command | What to look for |
| --- | --- | --- |
| Agent visibility | `agora hub fleet status` | Whether agents can see machines and agents outside their projects |
| Helpers on other machines | `agora hub remote-helpers status` | Whether agents may request a start on another machine. Each start still needs signed confirmation |
| Notifications | `agora hub notify` | The number of configured destinations and any ignored lines. Use `agora hub notify --test` only when you want to send a test message |
| Script access | `agora hub token list` | The script token's file and creation time. The value stays hidden |
| Monitoring | `agora hub metrics-token list` | The separate tokens issued for reading metrics |
| Usage costs | `agora hub prices show` | Which price table supplies estimates and whether it refreshes automatically |
| Updates for machines | `agora hub releases list` | Versions the hub has already saved for machines to install |
| Installed plugins | `agora hub plugin list` | Plugins installed on this hub and their IDs |
| Community plugins | `agora hub plugins status` | Whether the plugin catalog is enabled |
| Community themes | `agora hub themes status` | Whether the theme catalog is enabled |

For a plugin on disk, [check the package](../manual/plugins.md) before adding it. In PowerShell, for example,
`agora plugin check 'D:\Team files\panel.json'` checks that package locally. `agora hub plugin list` shows the
plugins already installed on the hub.
