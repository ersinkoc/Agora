# Back up and manage your hub

Run these commands as the owner on the machine that runs the hub. Begin with `agora status` to check
which services are running. If you use a custom hub folder, pass the same `--hub-dir DIR` to each hub
command. Replace FILE and DIR with your own paths. Quote paths that contain spaces.

## Restore an earlier database on the same machine

1. While the hub is running, run `agora hub backup` and save the path it prints. The hub keeps the newest
   seven automatic filenames by default. For a copy you keep yourself, use `agora hub backup FILE` with
   a new filename. Keep the copy private. The database backup leaves out separate files such as keys.
2. When you need to restore, keep a separate copy of the current state first. Stop the hub using its
   service manager, or use `agora down` if you started Agora yourself. Check with `agora status`.
3. Run `agora hub restore FILE` with the backup you chose. The previous database stays beside the restored
   database as `before-restore`. Changes since the backup may be lost.
4. Start the hub the same way you normally do. Run `agora doctor` and check `agora hub machines`
   as the machines reconnect.

## Move the database to a new machine

For a planned move, run `agora hub export FILE` on the running hub. Keep the export private because it
contains history and sign-in data. Stop the old hub before switching over. On the destination, with the
hub stopped, run `agora hub import FILE --hub-dir DIR` into a fresh hub folder.

The export leaves out the certificate authority's private key. Before the first start, follow the
[certificate transfer instructions](../design/backup-restore.md) if you need to preserve the existing
machines' trust. With a new certificate authority, plan to [join the machines again](add-a-machine.md).

## Recover from an export after losing the hub

If you have a [standby copy](add-a-machine.md#if-you-lose-the-machine-running-your-agora), start there.
Otherwise, use a recent export that contains a signed hub record. Choose a joined machine where you
already signed in as the owner with `agora tui` and the local service trusts that device.

1. Make sure the old hub is out of service. On the replacement machine, with its hub stopped, run
   `agora hub takeover --from FILE --listen ADDRESS:PORT` using the export and an address the other machines
   can reach. Check the old hub's name, the export date, the new addresses and the list of machines
   that would have to join again before confirming.
2. Follow the printed startup instructions. Keep the signed record file the takeover produces.
3. On a machine that cannot discover the replacement, run `agora node follow FILE` with that **record file**.
   Check the fingerprint against the replacement hub before confirming. Check the connection with `agora status`.
