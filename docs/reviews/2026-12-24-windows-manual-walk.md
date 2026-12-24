# Following the Windows instructions in two shells (t-14127)

On 2026-12-24, WHITE ran the Windows command-line steps from the [install guide](../guides/install.md),
[adding a machine](../guides/add-a-machine.md) and the [files](../manual/files.md), [themes](../manual/themes.md)
and [scripting](../manual/scripting.md) pages. The shells were Windows PowerShell 5.1.26100.10248 and PowerShell 7.7.1
on Windows build 26300. Each used its own profile, PATH, temporary files, program folder and `AGORA_HOME`.
The program was a debug build of `b9c9c967b` without the embedded web app. Its version string was still 0.3.98.

## First start and a terminal

- In each shell, `(Get-Command agora.exe).Source`, the absolute path under `$env:LOCALAPPDATA`, the settings
  folder example and `git --version` found the intended files. For the installer itself the separate release check
  used the published 0.3.98 in both shells. It verified the package and left `wing.exe` absent.
- In a Windows pseudoconsole, `agora --ui none` asked for a role, network access, resume after restart and login
  startup. The answers were 1, Enter, Enter, n. The saved settings had both roles, a loopback listener and automatic
  resume. Starting again, `agora status`, `agora doctor`, `agora down`, starting via a hard link named `wing.exe`
  and `agora down --agents` worked in both shells. No login task was installed.
- The files page had a shell example using `mkdir -p` and shell parameter expansion. The new PowerShell block ran
  from that page in both shells, using the JSON at the end of `agora manual themes`. In `agora tui`, pressing
  `t` listed Slate teal and marked an extra file containing only `{}` as unusable. The English and Turkish blocks match.
- `agora agent start shell --cwd .` and `agora agent list` supplied an ID for `agora terminal attach`. After the
  shell started, an echo marker and its output appeared in both shells. Ctrl+] detached and `agora agent stop`
  succeeded. An earlier fixed four-second wait missed the marker once in pwsh. The repeat allowed ten seconds.

## Joining and declining

With piped input, `agora pair open` asked for a terminal and opened nothing. In the pseudoconsole it printed
the ten-minute window and fingerprint. From a second scratch home, `agora join 127.0.0.1:7443 --id proof170`
showed the same number as the first terminal. Answering no on the first terminal gave “The owner said no.
Nothing was saved.” on the second. After `agora pair close`, `agora pair status` said it was closed.
`agora hub machines` had no second machine. The folder and device lists were empty. The standby list had no
grants and `agora hub record` reported no saved address.

## Updating the two names

Both shells gave the same results. No service was running during the updates.

1. `agora update --check` reported 0.3.98. A check against a missing local release directory exited 1.
   A misspelled command (`agora statuz`) named the error and exited 2.
2. Running `agora update --version 0.3.97` from the build of main made both names refer to the same 0.3.97 file.
   `wing run` reported an unknown command. The 0.3.97 program's own `agora update` installed 0.3.98 but left
   `wing.exe` at 0.3.97. The published 0.3.98's `agora doctor` did not mention the second name.
3. With the old `wing.exe` and matching `agora.exe.old` still there, the test put the build of main at `agora.exe`.
   On the first `agora --ui none` both names became hard links to that build, verified by file identity and SHA-256.
   The old file was gone. This tests the recovery in `886a97a5a` before the 0.3.99 release.
4. In a separate removal check, deleting both program names immediately after the rollback left only
   `agora.exe.old` in the program folder.

These checks used loopback and hidden consoles. They did not exercise LAN discovery, firewall prompts, approval
of another machine, failover, real login tasks, visible browser or desktop controls, or changes to the user's PATH.
