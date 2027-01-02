# Files: where each file lives and how it is read

Agora keeps this machine's files in the **Agora folder**. The paths below start there.
If you set `AGORA_HOME`, Agora uses that folder. Otherwise it uses `~/.agora`.
On Windows, when `AGORA_HOME` is unset, Agora uses `$env:HOME\.agora` if `HOME` is set and
`$env:USERPROFILE\.agora` otherwise. Run `agora status` on a configured machine to see the path to `machine.toml`.

## Files a person, or an agent for them, may write

| Path | What it is | How it is read |
| --- | --- | --- |
| `themes/NAME.json` | a theme for the terminal client (`agora manual themes`) | every `*.json` directly in the folder, at most 200, by name; a file over 256 KiB is refused before it is read; read again while in use when it changes |
| `layouts/NAME.json` | a saved layout of the terminal client (`agora manual layouts`) | at most 50 listed; a name of at most 60 characters; a file over 256 KiB is refused before it is read |
| `keybindings.json` | the terminal client's own keys (`agora manual keys`) | read when `agora tui` starts; a file over 64 KiB is refused before it is read; a problem leaves the default keys in force |
| `manifests/NAME.toml` | an agent kind added on this machine: how to start it and read its state | read when the node starts, and a new or changed file again before it lists kinds or starts an agent; a file that does not parse is skipped. `agora agent kinds` lists what it read, `agora doctor` names a file it skipped, `agora agent explain` tests a screen rule |

After writing a theme or layout, tell the person how to choose it: `t` in `agora tui` for a theme, **Use layout “NAME”** in its
commands for a layout. A keybindings file is used at the next start of `agora tui`.

## Files the terminal client keeps

| Path | What it is |
| --- | --- |
| `tui-theme` | the theme in use: one line, `terminal`, `built-in ID`, `file dark NAME.json` or `file light NAME.json` |
| `tui-layout.json` | the arrangement in use: `{ "version": 1, "layout", "focus", "zoom" }` |

The client writes these when the person chooses. Anything else in `tui-theme` means no theme.

## Files of the machine's owner

Do not change these unless the person asks, and show them the change first.

| Path | What it is |
| --- | --- |
| `machine.toml` | what this machine runs (its roles, which interface opens, the hub's address and folder); written by `agora` the first time; never a secret |
| `data/policy` | what the owner allows on this machine: `key = value` lines, `#` for comments. The hub can never widen it. Most settings are read at start. The node follows changes to `signed_commands`, `flow` and `resume.restore_permissions` while it runs. A line it does not understand makes it refuse launch options that skip permissions. A file it cannot read, or a `signed_commands` line without `=` or with a value that is not command names separated by commas, makes every command that changes something need a grant. `agora doctor` shows how it was read |
| `data/trusted-devices` | the devices whose signatures this machine accepts; change it with `agora wing trust --from-hub` and `agora wing untrust DEVICE_ID` only. The owner's own devices among them are listed in `data/trusted-devices.owners` (trusted from the hub's list of the owner's devices with a yes, or added by hand); only they may confirm the hub's address record (ADR-0086). A device trusted before that, or approved from another device, is offered by `agora wing trust --from-hub` to be marked |

## Files only Agora writes

Never edit these. They hold keys, certificates and the node's own state.

| Path | What it is |
| --- | --- |
| `node.sock` | the node's control socket (`agora manual scripting`) |
| `data/` | the node's ledger of agents, chat history, secrets and mesh IDs. Use `agora wing secret list` to see the names of stored secrets |
| `data/sessions/ledger.json`, `data/sessions/ledger-last.json` | the list of this machine's agents and a second copy of it. When the list is damaged or gone, the local service uses the copy and the running agents go on. To begin anew, stop the agents and the service with `agora down --agents`, then remove both files |
| `data/sessions/ledger.json.unreadable-…` | A copy of an earlier agent list the local service could not read. `agora doctor` and `agora status` show its path. When the list is empty, `agora agent list` prints the same warning on stderr. Move the copy somewhere safe outside this folder to clear the warning. |
| `link/` | this machine's certificate for the hub, from `agora join` or `agora wing enroll` |
| `hub/` | default folder for the hub's database and keys on the machine running the hub |
| `hub/hub.db.before-raise` | your Agora's database as it was before an update that changed its form. It is kept for 7 days, then removed, and `agora status` names it. It may still hold what was removed since. Agora puts it back by itself when the updated program ends with an error before it is up |
| `hub/ca.pem` | the public certificate of your Agora's certificate authority. `agora hub ca path` locates it. Keep the private key `hub/ca.key` secret: its only copy should be the one you keep with your backup, where only you can read it |
| `hub/releases/` | copies of programs for other machines, kept only on the machine running your Agora. You may remove old copies here only on a machine that joined another Agora |
| `hub/backups/` | Agora saves a database copy here only when you run `agora hub backup`. By default, it keeps the newest seven copies it named itself. The copy excludes separate key files. Keep a copy outside this folder, together with `hub/ca.pem` and the secret `hub/ca.key`: without both, every machine has to join again after a restore. Tasks made, taken or reported after the backup do not come back. Use `agora hub backup FILE` with a distinct name, not Agora's `hub-<timestamp>.db` form, for a copy the automatic clean-up leaves alone |
| `logs/hub.log`, `logs/node.log` | logs; a line of Agora's own starts with its time in UTC (`2026-12-24T06:52:03Z`); one over 5 MiB at a start is renamed to `.1`. This is done when Agora starts the service itself, not for a service you run by hand in a terminal |
| `worktrees/` | git worktrees made for agents (`agora agent start KIND --worktree`) |
| `agents/` | programs installed by `agora agent install NAME --list FILE --root-key KEY` |
| `adapters/` | adapters installed by `agora adapter install NAME` |
| `m/` | each agent's own mesh socket (`agora manual mesh`) |
| `run/` | the lock, socket, key and process files of the local service and the agent keeper while they run |
| `tui-device.p8` | this machine's terminal-client device key, which signs what you confirm there. Keep it private |

`agora wing run --data DIR` selects the node's data folder. The hub link still comes from `link/` in
the Agora folder. An enrolled node started with `--data` prints the link folder at startup. To run
a separate node, set a separate `AGORA_HOME`. If it needs a hub connection, enroll it under a distinct node ID.

If `agora join` or re-enrollment says the local service is already running, run `agora down`, then `agora`, to use the new connection.

Secrets never go in a file you write: `agora wing secret set NAME` reads the value from standard input and keeps it on this machine.

Run `agora down` before running `agora hub restore FILE`. If the last address record in the backup names a different
certificate authority than the one in `ca.pem`, the command warns you and still restores the database. Machines enrolled
with the other authority may need to join again. The command keeps the previous database beside the restored one.
If you moved this Agora with `hub import`, its last address record may still name the previous authority.
If the backup has no readable record, you may see no warning even when the authorities differ.

For backup files made on Linux or macOS with 0.3.95 or older, run `chmod 600 FILE` if you keep them, so other users of that computer cannot read them.

## When your Agora refuses an update from this machine

If `agora doctor` says your Agora could not keep an update from this machine (`hub-event-refused`: it already holds a different update
with that number), the machine keeps its agents running but its updates no longer reach your Agora, however often it tries. To start
over on that machine: `agora down`, then `agora wing reset-buffer`, then `agora`. The command sets the waiting updates aside under
`data/events/events.refused.<time>.log` (kept for a support look; Agora never deletes it, and `agora doctor` names it), and the machine
then tells your Agora what it runs now. The updates that were waiting are not sent. It does nothing while the local service runs, or when
no update was refused. Report the refusal as a bug with its number too.

## Connect the desktop app

Enter the hub address and port in the app. Choose **Get it from this address** or paste the complete
output of `agora hub ca` from the machine that runs your Agora into **CA certificate**. On that same
machine, run `agora hub fingerprint` and compare the entire SHA-256 fingerprint with the one in the app.
If they differ, stop and check the address and certificate. When they match, select
**The fingerprints match** if shown and choose **Connect**. Repeat the check if the certificate changes.

The desktop app has its own update. Updating the service does not update the app; use the desktop installer for the new version.

## Kept by the web window, not in the folder

The web window keeps these in the browser. Themes, layouts and keybindings can be exported to a file and imported again; the file is in the
format of its topic. A plugin has no export: to load it again, use its package, or make one from its folder with `agora plugin pack FOLDER`.

| What | File | Topic |
| --- | --- | --- |
| themes | `theme.json` | `agora manual themes` |
| layouts | `layout.json` | `agora manual layouts` |
| keybindings | `keybindings.json` | `agora manual keys` |
| plugins | a package file | `agora manual plugins` |

If you edit agent names, account groups, projects or frame colours in one window, other windows in the same browser
pick up the changes. After an update, look for **Reload** in the status bar on a desktop or below the top bar on a phone.

The saved conversation of a chat agent that ended can still be read after its machine restarts the service.

If an ended chat fails to load, choose **Try again**. If the machine no longer has the agent's record, neither
**Resume** nor **Start again** can recover it. Choose **Start an agent** to begin a new conversation.

On a phone, open the summary of an ended terminal agent and choose **Last output**. Its last screen and recent lines are
read-only. The machine keeps them in memory for up to 24 hours for the last 16 agents to finish, up to 8 MiB in total.
Older output can disappear sooner. Starting the agent again, removing it or restarting Agora on that machine clears it.

To remove another device, open **Settings → Devices and trust**. Before you confirm, check how many sign-ins will end
and which other devices share them. This window stays signed in. Your machines stop accepting answers from the removed
device. Check the count shown after removal. If it is zero or missing, open **Sign-in and lock** to check for older
sign-ins and end them there.

A chat agent can keep working through an update. Messages waiting behind its current turn wait on and are sent when the
turn ends. A message can still be left out: for example when the agent itself ended, or when it holds a secret value
saved on that machine. After a restart, look in the conversation for **Not sent**. If Agora stopped while a message was being
sent, the conversation says that it is not certain the agent got it. In both cases choose **Send again** to put the saved
text back in the message box. Check the ending and reattach any missing images before you send it.

The same browser tab keeps unsent chat words and images, and the words of an unfinished task, through a page reload, including one for an update. These drafts are not exported with the files above. Waiting images share a 1.5 MiB allowance across drafts; when an image cannot be kept, the update notice warns before reloading or names the affected chat. Signing in as another person or to another hub clears saved drafts. Terminal settings and cleared agents also update at once in another window of the same browser.

### Pictures in a conversation

Select a picture you sent to see it larger. Use the arrows to move between pictures in the same message.
**Save image** downloads the picture on screen. If only the preview remains, the button is not shown.
Press Esc to return to the conversation.

## Example

Save the JSON example at the end of `agora manual themes` as `slate-teal.json` in a new folder.
Open a terminal in that folder.

On Windows, use PowerShell.

```powershell
$folder = if ($env:AGORA_HOME) {
    $env:AGORA_HOME
} elseif ($env:HOME) {
    Join-Path $env:HOME '.agora'
} else {
    Join-Path $env:USERPROFILE '.agora'
}
$themes = Join-Path $folder 'themes'
New-Item -ItemType Directory -Force -Path $themes | Out-Null
Copy-Item -LiteralPath .\slate-teal.json -Destination $themes
agora tui
```

On Linux or macOS, use your shell.

```sh
mkdir -p "${AGORA_HOME:-$HOME/.agora}/themes"
cp slate-teal.json "${AGORA_HOME:-$HOME/.agora}/themes/"
agora tui
```

In `agora tui`, `t` lists the theme. A file that cannot be used is listed as "can't be used", with every reason below it.

## Git checkouts that share object storage

Some checkouts made with `git clone --reference` or `git clone --shared` borrow objects from another local Git directory. To enable the changes view and worktree creation for such a checkout, use the machine that runs the node:

```sh
agora wing trust-alternates /path/to/checkout
```

Run it for a checkout whose reference stores you have verified, before starting or resuming agents there. Keep the checkout and its reference stores idle until the command finishes. The node must be running. Use the same `--data` and `--socket` arguments as the node if it uses custom paths. Registration is refused while the node knows of an agent in the checkout, a related worktree, or a reference store. This command supports absolute paths to direct local object stores. HTTP, chained alternates, and redirected object directories are refused.

The node keeps the record privately on that machine. If the files or their reference directories change, Git stops answering for that checkout and its derived worktrees. Verify the new settings before registering them again. To remove the record, run `agora wing trust-alternates /path/to/checkout --untrust`. Run `agora doctor` to see registered checkouts.

This protection relies on confinement. An unconfined agent runs as your account and can change that account's files, including the registry.

## Machine policy for restoring permissions

By default, when the node starts a new process to resume an interrupted agent, it tries to restore the
permission mode the owner explicitly chose at launch. A mode reported later by the running agent does
not count as a launch choice. The current agent definition, machine policy and confinement still apply.
If the agent supplied no session ID, the owner can use **Start again** to start a new conversation with
the same permission checks. Starting fresh when a saved session ID exists follows the normal rules for
a new launch.

To disable restoration on this machine, the owner can set this line in `data/policy`.

```text
resume.restore_permissions = false
```

The node reads the file again before restoring a launch choice. Remove the line or set `resume.restore_permissions = true` to restore the default. The setting does not
change an agent that is still running.

If the saved choice was to run without asking and the agent starts in asking mode, the lock in the window
explains why. Look for one of these messages.

- “This machine requires the agent to ask before acting” means the current machine rules require approval.
- “This machine has permission mode restoration turned off” means the local setting disables restoration.
- “The saved permission mode could no longer be applied” means the saved choice is no longer usable,
  for example because the agent no longer offers it.

## Flow permission

Run `agora wing flow status` as the user that runs the node on that machine. Set the permission with `agora wing flow off`,
`agora wing flow give`, or `agora wing flow give_and_check`. The latter two let agents receive flow tasks, and
`give_and_check` also allows checks. If the node was started with `--data DIR`, use the same argument on these commands.
The setting appears in the window when the node advertises it to the hub. The policy entries for other permissions are preserved.
The guide `docs/guides/flow-permission.md` (Let a machine take part in a flow) walks through the window's **Flow permission** section.

Turning off flows on this machine returns queued tasks and stops running checks. Switching to `give` also stops
running checks. Both rules apply to local and shared boards.

## Confined agents on Windows

Confinement on Windows is off unless the machine turns it on. A confined agent can read none of your account's registry (`HKCU`): your
settings, the names of your installed programs and your policies stay closed to it, as the files in your profile do. Windows
PowerShell 5.1 and PowerShell 7 read a policy value in `HKCU` each time they start, so they do not start in a confined agent; its
shell is `cmd`, and `agora doctor` says why. This is a limit of the rule that keeps your registry closed, not a fault to report.

## Checking a shared Git folder on Windows

If Git reports that `.git/index.lock` already exists, wait for the other commands to finish.
Never remove or rename the lock while any Git command is running in that checkout. An empty file
can still be in use. If you cannot tell who holds it, leave it in place and ask the other users.

For a quick check in the project's terminal, you can avoid two common index updates:

- `git --no-optional-locks status --short` lists staged, unstaged and untracked files.
- `git -c diff.autoRefreshIndex=false diff HEAD` shows the patch for tracked files since the
  last commit. With `--raw`, Git can also list files whose timestamp alone changed.

These options apply to that one command. They do not clear a lock or change how agents run Git.
