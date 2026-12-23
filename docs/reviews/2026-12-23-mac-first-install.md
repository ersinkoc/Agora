# First macOS install of 0.3.95 (t-13686)

On 2026-12-23 a new person's home on macOS 27.2.1 (Apple silicon) went from the install command to a fake agent's reply in about
10 seconds, not counting the time to read and answer two questions. The Linux side is
[its own report](2026-12-23-linux-first-install.md).

| Step | Time (s) |
| --- | ---: |
| `curl … \| sh`: program and desktop app downloaded from the published release, checked and installed | 8.0 (9.3 the first time) |
| `agora`, choice 2, to the sign-in address (without the person's pauses) | 0.7 |
| Address opened to the window's first button | 0.4 to 0.5 |
| Agent started and its reply in the window | 0.6 to 0.7 |

## Procedure and limits

- The exact public command, the real release address and the real signatures, with the installer of `main`. The home was empty, the shell
  was zsh with the system's PATH only (no Homebrew). A fake agent gave the reply. The window was Chrome without a visible window; it
  accepted the local certificate by a switch.
- Everything ran in one sandbox that could write only to the test's own folder and could not start `launchctl` or read the keychain.
  The maintainer's program, shell files, login entry and app were compared before and after and are unchanged.
- **Not tried**, because each would touch this Mac outside the test: the login entry and its question on the first start (without
  `launchctl` Agora does not ask it), opening the desktop app, the message of Gatekeeper itself, `/Applications` (the sandbox made it read
  only, so the app went to `~/Applications`), installing as root, an Intel Mac.

## Results

| Case | Result |
| --- | --- |
| Second install over a running one, no controlling terminal | Finishes, asks nothing, each PATH line stays single |
| Second install with a terminal | Asks once whether Agora starts at login; `n` writes nothing |
| Home that cannot be written | Refused in plain words, nothing installed |
| Disk without room for the program | Refused, the folder stays empty |
| Disk with room for the program but not for the app | **Fault, fixed.** The installer stopped after the program: no PATH line, no release key for `agora update`, no next step, and a hidden `.Agora.app.new.…` was left. It now sets the program up, keeps an older app, leaves nothing half and says so (exit 1 only with `--desktop`) |
| No Apple command-line tools (played by a `git` that fails as Apple's stand-in does) | A plain folder works. `agora doctor` says that Git is missing. A separate worktree is refused in plain words. In a checkout the first agent's start calls `git` 18 times at once, then the background looks again every five minutes; on a real Mac each call opens Apple's dialog. **Fixed in t-13694:** `git` is not called until the tools are there |
| Removal by the guide | `agora down --agents` ended every process. The program, the app and the two PATH lines go; `~/.agora` (544 KiB), an empty `~/.local/bin` and an empty line in `.zshrc` and `.profile` stay |

## What a person had to know and no page said

- **Opening a downloaded app.** The guide said right-click > Open. Since macOS 15 that no longer works; the way is System Settings >
  Privacy & Security > Open Anyway. The guide says so now. The app is signed ad hoc, and `spctl` rejects it. The install script's download
  carries no quarantine mark, so an app it installs is not held up by this.
- **An agent's program outside the PATH.** `agora doctor` told everybody to run `agora service install` "again", also a person who never
  made a login entry. It now says to restart Agora from a terminal where the program runs, and names the login entry only for those who
  have one.
- Nothing else was missing: `curl`, `ssh-keygen` and `shasum` come with macOS, and the installer runs in its old Bash 3.2 as `sh`.
