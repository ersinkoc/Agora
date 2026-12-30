# Install Agora and open it

From nothing to the Agora window on one computer, in about five minutes. You need a terminal: Terminal on macOS, any terminal on
Linux, PowerShell on Windows. Install Agora from your own account. On a minimal Linux system, you may need an administrator to
install the required tools first.

**Using the desktop app?** [Connect the desktop app](#connect-the-desktop-app) with **Get it from this address**
or paste the certificate printed by `agora hub ca`. Before connecting, compare the fingerprint in the app
with `agora hub fingerprint` on the machine that runs your Agora.

## 1. Install the program

**Linux prerequisites.** The command below uses `curl` to download the installer and `ssh-keygen` (OpenSSH 8.1 or newer) to
check the signature. On a minimal Debian or Ubuntu system that lacks them, install these packages first.

```sh
sudo apt update
sudo apt install ca-certificates curl openssh-client
```

If you administer the system from a root terminal, run the two package commands without `sudo`. Then switch to your own account
for the Agora install.

**Linux and macOS:**
```
curl -fsSL https://raw.githubusercontent.com/ersinkoc/Agora/main/install.sh | sh
```
**Windows (PowerShell):**
```powershell
& ([scriptblock]::Create((Invoke-RestMethod https://raw.githubusercontent.com/ersinkoc/Agora/main/install.ps1)))
```

The following example is from Linux. Your version and folder may differ.
```
Downloading agora X.Y.Z for x86_64-unknown-linux-gnu
Checksum and release signature verified
Installed /home/you/.local/bin/agora (Agora X.Y.Z)
Added /home/you/.local/bin to PATH in /home/you/.profile
Next: run 'agora' to set this machine up (it asks whether to start agora when you log in).
Open a new terminal (or run: export PATH="/home/you/.local/bin:$PATH") to use agora.
```
The startup files named on the `Added ... to PATH` lines depend on your shell. On macOS with Zsh they include `~/.zshrc` and
`~/.profile`. With Bash the
line also goes into the first of `~/.bash_profile`, `~/.bash_login` and `~/.profile` that you have, because a login terminal reads
only that one. If a file cannot be written, the installer shows the line to add yourself.
On Windows the default folder is `%LOCALAPPDATA%\Programs\agora`. If `agora.exe` is already on `PATH`
inside your user profile, the installer updates that copy in place. `-Dir` or `AGORA_INSTALL_DIR` selects a different folder.
After opening a new PowerShell window, check which copy runs with `(Get-Command agora.exe).Source`.
The installer checks the download's checksum and the release signature before it changes anything. It never stops an Agora that is
already running.

If the Windows installer prints **Run this command to open Agora**, copy the entire line below it into PowerShell,
including the `&` and the quotes. This works even when the installer could not add the folder to your user `PATH`.
To use the short command `agora` in new terminals, add that folder to your user `PATH`.

**Open a new terminal** after a `PATH` change. To stay in the current Bash or Zsh terminal with the default install
folder, run `export PATH="$HOME/.local/bin:$PATH"` before `agora`. If the terminal still cannot find `agora`, follow the step for your system.

- **Linux or macOS** — Run the `export PATH=...` command the installer printed in the terminal you want to use.
- **Windows (PowerShell)** — Check the default installation with `& "$env:LOCALAPPDATA\Programs\agora\agora.exe" --version`.
  If the installer printed a different path, use that path between the quotes. Add the folder containing `agora.exe` to your
  user `PATH`, then open a new terminal.

Windows PowerShell 5.1 can garble accented letters when redirecting output to a file. If `agora --help > help.txt`
does this, run `[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)` in that PowerShell session before trying
the command again. This tells PowerShell to read the program's output as UTF-8.

### Find your settings in PowerShell

In these guides, `~/.agora` stands for the program's home folder. To find the folder the command will use in this session,
run the following in PowerShell. Use the same account and environment as the local service.

```powershell
$agoraHome = if ($env:AGORA_HOME) {
    $env:AGORA_HOME
} elseif ($env:HOME) {
    Join-Path $env:HOME '.agora'
} else {
    Join-Path $env:USERPROFILE '.agora'
}
$agoraHome
```

The machine settings are in `machine.toml` there. The default local policy is in `data\policy` and the default hub policy
is in `hub\hub-policy.toml`. A custom `--data` or `--hub-dir` changes the corresponding folder. Use a full path in a native
command, especially in Windows PowerShell 5.1. For example, `Join-Path $agoraHome 'hub\ca.pem'` gives the default public
certificate path. In PowerShell, write `$env:LOCALAPPDATA` for the folder File Explorer calls `%LOCALAPPDATA%`.

## 2. Set up this machine

For a separate worktree, check that `git --version` prints a version on the machine that runs the agent.
On macOS this check can offer to install Apple's command-line tools. If you need them, run `xcode-select --install`
and follow [Apple's instructions](https://developer.apple.com/documentation/xcode/installing-the-command-line-tools).
Agora itself never opens that offer, and uses Git without a restart once the tools are installed.
You can also start an agent in a plain folder without a separate worktree.

If Git stops working, the local service waits five minutes before checking for changes in the background
again. Starting an agent prompts an earlier check. You can still ask for changes during the wait.

If you already have a project in Git with at least one commit, open its checkout in your terminal so it appears under **Known** when you start an agent. You can also run this from any folder and choose a working folder later. Type:
```
agora
```
The first time, it asks:
```
Welcome to Agora. What should this machine do?
1) Start Agora here: your agents run on this machine and you open them from here
2) Just this machine, alone
3) Join an Agora that runs on another machine
Type 1, 2 or 3 and press Enter:
```
Type `1` and press Enter. Then two questions:

- `Let other machines of yours connect? [y/N]`: press Enter (no) if this is your only computer for now. Answer `y` if you will
  add another computer on your network soon; you can also change it later (see [Add a machine](add-a-machine.md)).
- `Bring agents back by themselves after a restart? [Y/n]`: Enter (yes) is right for most people.

It says `Saved in /home/you/.agora/machine.toml.`, `Starting the Agora service…` and `Starting the local service…`, and asks one
last question (on Windows, macOS, and Linux with systemd):

- `Start Agora when you log in? [Y/n]`: Enter (yes) starts Agora at every login, for you only, and says what it registers. Answer
  `n` to start it yourself with `agora` each time (`agora service install` sets it up later).
  If your session cannot register a login service, Agora still runs now. Start it with `agora` after your next login,
  or run `agora service install` from a session with access to your user service manager.

On a computer with a desktop, your browser opens the window, already signed in.

In an SSH session or on Linux without a display, `agora` opens the terminal interface. Press `q` to leave it and keep Agora
running. Run `agora web` to get a browser sign-in address. The address works once and expires in 10 minutes. A
`https://localhost:7443/` address opens in a browser on the computer running Agora. To open the window from another device, see
[Reach your Agora from a phone or another city](remote-hub.md).

**Windows:** the first time Agora listens on your network, Windows Firewall asks once. Allow it on private networks, or your other
machines cannot reach it.

If you see “could not leave the job of the terminal”, start `agora` from Windows Terminal or a separate PowerShell window
outside Agora so closing the original terminal will not stop the services.

## 3. The first look at the window

1. **The browser warns about the certificate.** Agora made its own certificate, which your browser does not know yet. Proceed
   past the warning only for the `https://localhost` address that `agora` opened or printed on this computer. For access from
   another device, follow [Reach your Agora from a phone or another city](remote-hub.md).
2. **If you see "Confirm your Agora's address"**, run `agora hub fingerprint` in a terminal on this computer. Compare its CA
   fingerprint with the fingerprint on the card. Choose **Confirm** only if they match. Your machines use the confirmed address
   to find your Agora again if its address changes. If you set Agora up to listen on this computer only, the window can open
   straight to Home. Keep Agora's CA out of your system's trusted certificates.
3. **Home** says "Your machines are ready. Start the first agent." with **Start an agent** and **Add a machine**. The
   line at the bottom left says "1 machine online" with a green dot. Choose it, or **Machines** on the bar on the left, to see your
   computer.

For the offline manual, open **Settings** → **About and updates** → **Open the manual for this version**.
On the release page, download `manual-<version>.zip`, extract it and open `index.html`. Choose **Türkçe** for the
Turkish pages or open `tr/index.html` directly. The command-line topic text is in English.

Next: [Start an agent](add-an-agent.md).

## The desktop app (optional)

The window also comes as its own app, without a browser tab. Every release since 0.3.61 carries its installers beside the `agora`
program, on the [releases page](https://github.com/ersinkoc/Agora/releases):

| System | File | Install |
| --- | --- | --- |
| Linux | `agora-desktop-linux-x86_64.AppImage` | Put it in `~/.local/bin` or `~/Applications` and make it runnable (`chmod +x`). It needs WebKitGTK 4.1 (`libwebkit2gtk-4.1-0`) |
| Linux (Debian, Ubuntu) | `agora-desktop-linux-amd64.deb` | `sudo apt install ./agora-desktop-linux-amd64.deb` (installs `agora-desktop` and its menu entry) |
| macOS | `agora-desktop-macos-arm64.dmg` | Open it and drag Agora to Applications |
| Windows | `agora-desktop-windows-x64.setup.exe` | Run it; it installs for you only, no administrator rights |

**With the install script.** The script installs the app for this system beside the program, checked the same way before anything
changes (its `.sha256`, its release signature, from 0.3.63 the release's signed desktop manifest, which names each installer's size and
SHA-256 for that version, and on macOS and Windows that it is the release's version).
Use the [install command for your system](#1-install-the-program).

To install the program alone, pass `--no-desktop` to the Linux or macOS installer. In PowerShell, append `-NoDesktop`
to the command in step 1. If you saved `install.ps1` locally, use `& .\install.ps1 -NoDesktop`.
To request the app, use `--desktop` (`-Desktop` on Windows). On a Mac, check the installer's output even if it succeeds.
An Intel Mac gets only the program. On Apple silicon, if the app at the destination is running, the installer updates
the program and leaves the app alone. Quit the app and run the command the installer prints. If the disk has no room for the app, the
installer sets the program up, keeps an older app and says so.
Choose only one of these options.

On Linux (x86_64) the script puts the runnable AppImage beside the program. The `agora desktop` command looks
for AppImages in `~/.local/bin` and `~/Applications` even if you installed elsewhere. Installing the `.deb` requires root and is a separate step.
On a Mac with Apple silicon it copies `Agora.app` from the disk image to `/Applications` when you may write there, else to `~/Applications`. On Windows it
runs the setup silently for you only (`%LOCALAPPDATA%\Agora`, a desktop shortcut too). The app is left out, with one line saying why,
when `install.sh` runs as root (Linux, macOS), on a Linux machine with no graphical session (no `DISPLAY`, no `WAYLAND_DISPLAY`, and no desktop
environment installed: a server you reach over SSH; a desktop computer you reach over SSH still gets it), for a release older than
0.3.61, and for a release whose installers are not published yet (on Windows too, where there is no root and no graphical-session case). A system with no installer in the release (Linux on Arm, a Mac with Intel) gets the program alone.
On Windows, if the installer detects a running app, it warns and leaves the app alone even with `-Desktop`. Quit it and retry.
On Linux the running AppImage keeps its file until it is closed, and the next start uses the new one.

**By hand (Linux shell).** Each file has a `.sha256` and a release signature (`.sig`) beside it. Check them before you install, as `agora update` does
for the program: `sha256sum -c agora-desktop-….sha256`, then, with the release key from
[docs/security/release-key.pub](../security/release-key.pub) in a file `allowed_signers` as `agora-release <key>`:
`ssh-keygen -Y verify -f allowed_signers -I agora-release -n file -s FILE.sig < FILE`.

PowerShell does not support the `< FILE` input redirection above. On Windows, use the PowerShell installer in step 1
for the verified download. It checks the setup program before running it. Close a running desktop app first, or the script
leaves that app in place.

The installers are not signed with an Apple or Microsoft code-signing identity yet. macOS therefore blocks an app from a disk image you
downloaded with a browser the first time you open it: close the message, open **System Settings > Privacy & Security**, choose
**Open Anyway** beside Agora and confirm. (On macOS 14 and older, right-click > Open does the same.) The install script checks the
release's signature itself and leaves no such mark, so the app it installs is not blocked for this reason. Windows SmartScreen asks you
to choose More info > Run anyway.

### Connect the desktop app

1. On **Connect to your Agora**, enter **Your Agora's address** with its port, for example `192.168.2.111:7443`.
   If `agora desktop` already filled in the correct address and certificate, go to step 3.
2. Choose **Get it from this address**. If the app cannot get the certificate, run `agora hub ca` on
   the machine that runs your Agora. Paste the complete output, including the first and last lines,
   into **CA certificate**.
3. On the machine that runs your Agora, run `agora hub fingerprint`. Compare the entire SHA-256
   fingerprint with the one shown in the app. If they differ, stop and check the address and certificate.
   If a saved certificate has changed, verify the new fingerprint before accepting it.
4. Only when the fingerprints match, tick **The fingerprints match** if shown and choose **Connect**.

To locate the public certificate, run `agora hub ca path` on the hub machine. The default file is
`~/.agora/hub/ca.pem` (a joined machine keeps its copy in `~/.agora/link/ca.pem`). With `AGORA_HOME` set,
use that folder in place of `~/.agora`. For a custom hub folder, pass `--hub-dir DIR` to each hub command
above, using the folder named by `hub_dir` in `machine.toml`. Keep the private key `ca.key` on the hub machine.

### Update the desktop app

The app updates separately. `agora update` updates the command-line program and leaves the app alone. When it finds the app
and the release offers an installer for this system, it gives the link if the app is older or the versions cannot be compared.
On Apple silicon it checks `/Applications/Agora.app` before `~/Applications/Agora.app` and reads the version from
`Contents/Info.plist`. If both copies exist, check which one you open. On Windows it reads the program's version resource,
and on Linux it reads the version from an AppImage named as it is built (`Agora_0.3.61_amd64.AppImage`) or from the installed `.deb`. The release's
`agora-desktop-linux-x86_64.AppImage` name holds no version, so `agora update` reads the release's signed installers' manifest instead
(`agora-desktop-manifest.json`, from 0.3.63): when its signature verifies and its entry names exactly this file's size and SHA-256, the
app is that release and no link follows. The file is only read, never run. Any other file, or a release without the manifest, gets the
link with "if it is older than" the release, as before.

## Update and restart

**Where the releases come from.** `agora update`, a hub's own check for new versions and the install scripts look for releases at
`github.com/agorawing/agora` first and then at `github.com/ersinkoc/Agora`: `agora update` and the hub's check take them from the one that
names the newest version, and the install scripts the newest release whose signature checks out under the release key (an install that cannot check signatures, without `ssh-keygen` or with `--unsigned`, takes the first address that answers). An address that serves what the key does not accept is passed by, and `agora update` names it each time.
One that has not published the release yet (the new address before the repository moves there) is passed by without a word when
another address provides it; when none does, each address is named.
If the repository moves to a new address, a clone you made earlier can keep its old remote: GitHub forwards the old address, and Agora treats clones made before and after the move as one project.
To use another address (a mirror of your own), set `AGORA_RELEASE_URL` to it, or write it on one line in a file `release-url` in the data
folder (`~/.agora`); several addresses on that line are tried in order. For one run, `agora update --release-url ADDRESS` does the same, and
the install scripts take `--base-url ADDRESS` (Windows: `-BaseUrl`). The addresses end in `/releases/download` (the scripts also accept
`/releases`). Whatever the address, nothing is installed that the release key does not sign. `agora doctor` shows which one is in use.
The updater and hub follow redirects to a different host or path. If the configured address starts with HTTPS, every
redirect must also use HTTPS. An explicitly configured HTTP mirror may use HTTP or HTTPS. Neither can redirect to a local file.
A local release folder named with `--release-url file:///…` reads files directly and follows no redirects.
The install scripts take their files over HTTPS only, also after a redirect, and follow at most five redirects: an address that is
not HTTPS, or a sixth redirect, is refused and named, without the address's user or query.

Run `agora update` on the hub machine first, then on each connected machine. Update the desktop app
separately using the installer or the script above.

For the browser trust option and terminal link panels, use 0.3.77 or later on both sides.

The program has a second name, `wing`, installed beside it: on Linux and macOS a link to `agora`, on Windows the file `wing.exe`.
`wing run` is `agora wing run`, and every other command works the same under either name.

- The installer makes it only where no other program named `wing` is in that folder or on your PATH, and never replaces one; it says so,
  and `agora` works the same. `agora update` makes it under the same rule when you run it in your own terminal, also when there is nothing
  newer to install (from 0.3.100 on; 0.3.99 makes it only with an update). An update that a version older than 0.3.99 runs does not make
  it: type `agora update` once more afterwards. Beside a release older than 0.3.99, which does not know the name, the installer makes none.
- On Windows `wing.exe` is a hard link or a copy of `agora.exe`. Updates run by 0.3.99 or later renew it.
  Earlier programs leave it alone. When the local service first starts on 0.3.99 or later, it can also renew a stale
  `wing.exe` if it still matches a copy of `agora.exe` set aside by an update.
  If a locked file or antivirus software prevents renewal, the next start tries again. If `agora update` or `agora doctor`
  reports an old copy, check that it belongs to Agora before deleting it and running the installer again.
- On Windows the services that `wing` starts run as `agora.exe`, so the firewall sees one program. Only `wing hub run` and `wing node run`
  typed by hand run as `wing.exe`, and Windows Firewall may ask about that separately: type `agora` there.
- After an update back to a release older than the second name, `wing run` gives that release's usage error: type `agora` instead. On Windows a
  file `wing.exe.old` can stay beside it; you can delete it.
- Started as `wing`, the program acts on the `agora` beside it only when that file is this program (the same bytes); another program's
  `agora` there is never updated.

A command-line update downloads into a private folder under `~/.agora/update-work` (or `$AGORA_HOME/update-work`).
If you stop it halfway through, run `agora update` again to clear unfinished downloads. If another update
holds the folder, wait for it to finish. A check with `--check` leaves the folder alone. When the data folder
does not exist or cannot be written, the command can still use a temporary folder for this run. It never searches the system
temporary folder for old downloads.

**On Linux and macOS with many agents.** Run `agora status` after restarting to check which version is running. From 0.3.94, each
new hub, standby, node and keeper tries to raise its own open-file limit to 10,240 or the system hard limit, whichever is
lower. A higher limit stays as it is. This does not change your shell's limit. Windows skips this step. An older keeper can stay running through
`agora down` and `agora`, with its old limit. If this still prevents starts, save your work and wait until you can stop
**all agents and open Agora terminals on this machine**. Then run `agora down --agents`. Once it succeeds, run `agora`. The next agent that needs
a keeper can start a new one. Your login entries stay in place.
With automatic resume on, agents with a saved conversation can return on their own, but you need to restart other agents and
reopen terminals by hand. If the keeper does not answer, the command ends the agents itself and names any it could not be sure about. An agent that comes back in the same conversation within a day gets the messages it had not read; an agent
started on a new conversation does not, and the senders are told that those messages were deleted.

### Preview releases

Some releases come first as previews, tagged `vX.Y.Z-preview.N`. They are signed with the same release key, but GitHub lists them as
pre-releases, never as the latest release. So the install scripts, `agora update` without a version and a hub's own check for new
versions never pick one up by themselves.

- **One machine, by hand.** Name the version: `agora update --version X.Y.Z-preview.1`, or `install.sh --version X.Y.Z-preview.1`.
- **Machines that follow your hub.** Keep the preview on the hub with `agora hub releases add X.Y.Z-preview.1 --channel preview`. A
  machine whose policy file says `update.channel = preview` is offered it, and `update.auto = preview` takes it by itself. A machine on
  the stable channel (the default) is never offered a preview and never applies one.
- **Going back.** Install a stable release by its version (`agora update --version X.Y.Z`), and set `update.channel` back to `stable`
  (or remove the line). Let your agents read their messages first: 0.3.99 and older versions lose the unread ones behind a notice that
  an agent's role changed or its task was handed on. Stop a flow that carries several tasks at once first, or let it come down to one: 0.3.111
  and older versions show it as running but give nothing and say nothing, and a machine's own board with two or more tasks in a flow cannot
  be read there until you install the newer version again. Agents that run in a second keeper (`agora update` says so before it changes
  anything) keep running, but 0.3.101 cannot open their terminals and its `agora down --agents` does not end them. Install the newer
  version again to have them back, or end all agents with `agora down --agents` before you go back. Going back to 0.3.100 or older on the hub's machine needs no
  database backup, but there a removed device stays signed in until you end its sign-in too.

On its first start with 0.3.77, the hub reads its full history. It saves a private copy of its state
beside the database in `*.replay.*` files on a clean shutdown and during use, about once an hour or
every 50,000 events. The next restart can load that copy and read only later events. If the copy is
missing or unusable, the hub reads the full history again. Keep your regular database backups.
The copy speeds up restarts and cannot replace a backup.

## Set up the signed Linux root updater

Run this once on a Linux machine whose login services already use the AppArmor root copy at `/usr/libexec/agora-step/agora`.
Run the commands from the node's login account so setup records the correct UID. Use a release that includes the root updater.

1. Put the release binary, its `.sig` and `.sha256`, and `agora-manifest.json` and `agora-manifest.json.sig` in a directory you
   own. Keep the directory and its parents closed to writes by other unprivileged accounts. Set `release_dir` to that absolute
   path and `pin` to the published [release key](../security/release-key.pub). On Arm, set `asset` to `agora-aarch64-unknown-linux-gnu`.

   ```sh
   release_dir=/absolute/path/to/release-files
   pin=/absolute/path/to/Agora/docs/security/release-key.pub
   asset=agora-x86_64-unknown-linux-gnu
   cd "$release_dir"
   sha256sum -c "$asset.sha256"
   ssh-keygen -Y verify -f "$pin" -I agora-release -n file -s "$asset.sig" < "$asset"
   ssh-keygen -Y verify -f "$pin" -I agora-release -n agora-release-manifest -s agora-manifest.json.sig < agora-manifest.json
   ```

2. After all three checks pass, install the verified root copy and run setup with the same files.

   ```sh
   sudo install -o root -g root -m 0755 "$asset" /usr/libexec/agora-step/agora
   sudo /usr/libexec/agora-step/agora root-step setup "$(id -u)" "$release_dir"
   ```

   Setup checks that the signed manifest matches the installed root copy, writes the root-owned trust pin and installs the systemd
   units. The stable channel is the default. Add `preview` after `"$release_dir"` for a signed preview release. The account and
   channel stay fixed at setup.

3. For the dry run, copy the same five files into the inbox as the login user. Leave the ready marker absent so the watcher has
   no update to apply. Run `verify` and check that it reports the signed version as already installed in the root-owned copy.

   ```sh
   cp -- "$asset" "$asset.sig" "$asset.sha256" agora-manifest.json agora-manifest.json.sig /var/lib/agora-root-update/inbox/
   sudo /usr/libexec/agora-step/agora root-step verify
   systemctl is-active agora-root-step.path
   ```

The check uses temporary staging and preserves the installed binary and restart state. The updater restarts the running node and
standby through their own user manager after a verified replacement. If that manager is unavailable, the restart stays pending
and is retried at boot or when another submission wakes the updater. The window and update command can continue to show the
administrator step until the root copy starts running the new version.

After setup, a normal signed `agora update` queues the verified release files for this updater, when it runs under the Agora folder
the login services run. An update run under another folder, such as a test's scratch one, leaves the updater alone, names the folder
the login services run and shows the manual step. When that folder cannot be read from their registration, the update and
`agora doctor` say so; reinstall them with `agora service install`. Run `agora doctor` to see the last version the updater completed, a replacement or restart in progress, or why the
updater could not apply the release. When the inbox is unavailable to your account, the update still installs the login account's
program and shows the manual administrator step.
If a submission is already being processed, wait for the updater to finish. After it finishes or you fix a blocked submission,
run `agora update --version VERSION` with the signed release to queue it again.

The watcher has a start limit. If repeated submissions put it in a failed state, an administrator can clear it with
`sudo systemctl reset-failed agora-root-step.path agora-root-step.service` and start it again with
`sudo systemctl start agora-root-step.path`.
The watcher also fails with "Too many open files" when root has no file watcher left, for example on a machine with many containers. A
release queued then waits: `agora update`, `agora status` and `agora doctor` say so. Install it with
`sudo systemctl start agora-root-step.service`, raise `fs.inotify.max_user_instances` (128 on many systems) and start the watcher.

If the helper needs repair, the manual root step still works. Verify the release signature and checksum, then use the `sudo install`
line printed by `agora update` and restart the node and standby login services. After a manual replacement, put the installed
release's signed files together as for setup, then reconcile the updater's saved version record as administrator:

```sh
sudo /usr/libexec/agora-step/agora root-step repair /absolute/path/to/release-files
```

Repair requires the installed program to match the verified release under the configured pin, channel and Linux target. The release
must be at least as new as the recorded one. If the installed program still matches either side of a pending transaction,
let the updater finish it. If an administrator has replaced it with a different signed release, repair can clear the pending
transaction once the installed release is newer than the pending version.

### Deliberate rollback

1. Stop and disable both system units. Keep the saved version record.

   ```sh
   sudo systemctl disable --now agora-root-step.path agora-root-step.service
   ```

2. Verify the older release's checksum and both signatures as in step 1 above. From the directory of that verified release,
   install its binary and restart the running login services.

   ```sh
   sudo install -o root -g root -m 0755 "$asset" /usr/libexec/agora-step/agora
   systemctl --user try-restart 'agora-node[.]service' 'agora-standby[.]service'
   ```

3. To resume automatic updates, verify and manually install a signed release that meets the recorded version floor. Restart the
   login services, then point `release_dir` to the absolute directory for that release.

   ```sh
   sudo /usr/libexec/agora-step/agora root-step repair "$release_dir"
   sudo systemctl enable agora-root-step.service
   sudo systemctl enable --now agora-root-step.path
   ```

   If a pending transaction still exists and the program matches either of its recorded binaries, re-enable both units and run
   `sudo systemctl start agora-root-step.service` to let the updater finish it.

## Every day

- `agora` opens your interface again and starts Agora first if it is stopped.
- `agora status` shows which services are running, their versions and addresses, and how many agents are running.
- `agora down` stops Agora on this machine. Agents whose terminals Agora keeps open continue running and return to the window the
  next time you run `agora`, including on Windows. Save your work before using `agora down --agents` to end all agents and close all open Agora terminals on this machine.
- **To restart Agora** after changing the address with `agora --listen ADDRESS:PORT` or updating, run
  `agora down`, then `agora`. On Linux with the login service, restart
  the service with `systemctl --user restart agora-hub agora-node`. Specify only `agora-node` on a machine you added. Include
  `agora-standby` on a machine that keeps a standby copy. The restarted local service reconnects to the agents held by the keeper.
  Check [which confined agents keep running](keep-confined-agents-running.md) before you restart.
  An agent keeps what it reports itself (Claude Code's hooks, for example) through the restart when the keeper that holds it (the
  small program that keeps agents running through a restart) is of this version or later. After an update, agents you
  start go to a new keeper beside the older one, which ends by itself with its last agent; nothing has to be stopped for it. An agent in
  the older keeper shows the state read from its screen until it is started again.
  If you use `agora down` and `agora` with the login service installed, Agora runs outside that service until the next login.
- **When the computer restarts, shuts down or you log off**, Agora writes what it knows about each agent first, and the agents
  stop with the computer. Nothing of Agora runs again until you log in (or run `agora`). Then the agents that can continue their own
  conversation come back by themselves if you answered yes to `Bring agents back by themselves after a restart?`; the rest wait in
  the window for Resume. Plain terminals do not come back: start new ones. Finish or commit what an agent is in the middle of first,
  and send what you typed: a command that was running and text not sent are lost. On Windows, Agora asks to be told of the end
  before the agents are, so that an agent the computer stops is not taken for one that finished.
- `agora doctor` checks everything Agora needs and says what is missing. Start here when something is wrong.
- Run `agora service status` to see what starts at login and what is running now. For each user, the local service,
  the hub and the standby each have their own login entry. Each entry starts one [settings folder](#find-your-settings-in-powershell).
  On Windows these entries are scheduled tasks. Check any other folder named in the output before you remove an entry.
  To start Agora yourself, run `agora service remove`, then `agora`. To start this folder at login instead of the other
  one, run `agora service remove`, then `agora service install`. This replaces the other folder's login entry.
- On the hub machine, `agora password status` tells you whether a screen password is set.
- **New releases.** Every 6 hours your Agora reads the newest stable release's signed list of files from GitHub and checks its signature
  (it downloads no program on its own). GitHub sees your Agora's address when it does. To turn this off, put the line
  `hub.releases.check = off` in `hub-policy.toml` in the hub folder. The default path is
  `~/.agora/hub/hub-policy.toml`. If you started the hub with `agora hub run --hub-dir DIR`, use `DIR/hub-policy.toml`.
- Closing the browser changes nothing: Agora and your agents keep running.

### Move the program on Windows

1. Run `(Get-Command agora.exe).Source` in PowerShell. Note the path and check `agora service status`.
2. Save your work and follow [step 1 below](#remove-agora). Leave the settings folder and everything in it where they are.
3. Choose a new folder you can write to, for example `$env:USERPROFILE\Tools`. Move `agora.exe` there.
   Move `wing.exe` with it only if it belongs to Agora.
4. Add the new folder to your user `PATH`. Remove the old folder only if no other tools use it.
   Open a new PowerShell window and check that `(Get-Command agora.exe).Source` shows the new path.
5. Run `agora`. If you want everything set up on this machine to start at login, run `agora service install`.
   Check `agora service status` again.

## Remove Agora

Stop the command-line program before removing it. The Windows desktop app is a separate installation.

1. **Stop it.** Save your work. Run `agora service status` and check any folder it names. If another folder still
   needs this program at login, stop here and leave both its entry and the program in place.
   If Agora starts at login, run `agora service remove`. Then run `agora down --agents` to stop the agents and close the
   terminals on this machine. Check `agora status` before deleting the program.
2. **Delete the program.** On Linux and macOS, delete `~/.local/bin/agora` and its second name `~/.local/bin/wing`, a link
   to it (or both in the folder named on the `Installed ...` line the installer printed). A `wing` that is no link to `agora` is another
   program: leave it. On Linux also delete `~/.local/bin/agora-desktop-linux-x86_64.AppImage`. On macOS delete `Agora.app` from
   `/Applications` or `~/Applications`. On Windows, use `(Get-Command agora.exe).Source` to locate the program, then delete `agora.exe`
   and its second name `wing.exe` in that folder; a `wing.exe` that is another program stays.
   Remove the installation folder only if it is dedicated to Agora. Keep unrelated files in a shared tools folder. If you also
   installed the desktop app, close it and uninstall it separately from **Settings → Apps → Installed apps**.
3. **Take the folder off `PATH`.** On Linux and macOS, delete the line that ends with `# added by the agora installer` from
   `~/.profile` and from `~/.bashrc`, `~/.bash_profile` or `~/.zshrc`, and with Fish delete `~/.config/fish/conf.d/agora.fish`.
   On Windows, remove the folder from your user `PATH` only if no other tools use it.
4. **Keep or delete your data.** The [settings folder](#find-your-settings-in-powershell) (`~/.agora` by default)
   holds this machine's identity, settings and logs, and
   on the machine that runs your Agora the sign-ins and history. Delete it only when you will not use this Agora again: it
   cannot be brought back.

## If something goes wrong

Run `agora doctor` on the affected machine. A disk warning identifies the data folder and remaining space
when less than 10% or less than 5 GB is free. A full disk is reported as a failure. Free space on the
disk that holds that folder; agents that are running go on. If startup
reports a read-only disk or denied access, check that the account running the service can write to the
named folder and that the disk is writable. Retry startup after fixing the reported problem.

| You see | Do |
| --- | --- |
| `agora: command not found` (or "not recognized" on Windows) | Open a new terminal. If it is still missing, follow the [steps for your system](#1-install-the-program) above |
| `error: ssh-keygen from OpenSSH 8.1 or newer is needed ...` | Install or update OpenSSH (on Windows: Settings > System > Optional features > OpenSSH Client), then run the installer again |
| `error: run this as the user who will use agora, not as root ...` | Run it without `sudo` |
| `error: this Linux uses musl libc (Alpine?) ...` | There is no release for it; build from source (`cargo build --release -p agora`) |
| The browser does not open | Run `agora web`: it opens it, or prints the address to open |
| The sign-in address says the code is used or expired | Run `agora web` again for a new one (each works once, for 10 minutes) |
| `agora status` says the Agora service or local service is not running | Run `agora doctor`, then look at the log it names (`~/.agora/logs/hub.log` or `node.log`) |
| Windows: `agora` stops working some time after installing | Windows Defender may have quarantined `agora.exe`. See "Windows Defender" in [Get started](../getting-started.md) |
