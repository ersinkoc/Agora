# First hour on macOS with 0.3.93

22 December 2026 · t-13367 · Apple silicon, macOS 27.2.1, English

The Git diagnosis shipped on main in `45f215162` and the watcher change in `4d77c9d06`.
The release observations below describe 0.3.93 before these changes.

## What needs attention

**A Git launcher that fails can make a good checkout look broken (F518420).** In a repository with a commit,
put an executable called `git` that exits 1 first on the test process's PATH. This models a launcher that exists
but cannot run Git. The release gave the generic `directory.git_root` error, as in the
[Linux](2026-12-22-linux-first-hour.md) and [Windows](2026-12-22-windows-first-hour.md) checks.
With the earlier fix on main (`c1177375d`), two fresh homes both suggested choosing a repository or running
`git init`. The same program's `doctor` said Git was missing. With F518420, both commands pointed to
`git --version` in both repeats. An ordinary agent start in that folder still worked.

On a Mac without developer tools, running Apple's Git launcher can offer to install the tools
([Apple's guide](https://developer.apple.com/documentation/xcode/installing-the-command-line-tools)).
The test never invoked that launcher. By inspection, first setup checks for a `.git` entry before trying
Git in the current folder. The node also checks configured projects. The background watcher considers
running agents' workspaces, once per distinct path. A plain folder outside a checkout fails the directory
check before Git runs. In a checkout a quick command failure could cause another attempt five seconds later
(F518421). Whether macOS repeats the dialog was not tested.

**Repeated calls to a failing Git launcher (F518421).** With the same stand-in logging every invocation,
start a fake adapter in the checkout, wait two seconds, then count calls over the next 12 seconds.
At `c1177375d` and with F518420 alone, the count rose from 13 to 15. Both extra calls were `ls-files`.
With F518421 on `4b9bdda20`, both runs stayed at 14. The extra initial call was the version check.
Each run logged the pause once. In another run, removing the stand-in and starting a second adapter
restored the watch before the five minutes elapsed. Both agents were idle and the log recorded recovery once.
The regression test also checks that a slow version probe or a failure confined to one repository leaves
the normal polling interval in place.

## Timed walk

The [README](../../README.md) manual checks used the Apple silicon CLI, SHA-256
`6e4e6856929779b096c00d158adbbf52b55f06be406687d42f6722d4d324b059`.
OpenSSH verified the executable and release manifest with the repository's release key. The target, size,
version and digest matched. The executable had an ad hoc Apple signature. The curl download had no
quarantine attribute. Browser download and Gatekeeper handling were read only.

Times are wall seconds, including process startup and scripted replies. Other builds ran during some checks.
The host and peer had separate temporary home directories, settings and identities on one Mac.

| Step | Seconds | Result |
| --- | ---: | --- |
| Download the five files | 3.02 | CLI, checksum, release manifest and both signatures. Excludes verification. |
| First `agora --version` | 0.37 | 0.3.93, on a process-only PATH. |
| First setup on a private terminal | 0.43 | Chose 1, local only, automatic return, declined login startup. Used `--ui none --listen 127.0.0.1:PORT` to keep the session local. |
| `agora status` and `agora project init --cwd .` | 0.008 / 0.021 | Both services up, project identity in `Proje Türkçe Iğdır`, settings under `ev Çığ`. |
| `agora doctor` and `agora update --check` | 0.039 / 1.41 | Both exited 0. The newest release was 0.3.93. |
| `agora agent start fake-adapter --cwd .` | 0.36 | The temporary manifest ran a local test build of `agora-fake-agent --adapter`. The agent reached idle. |
| `agora web` and sign-in | 0.010 / 1.80 | Headless Chrome showed the idle agent and the full project name. Includes a 1.4 s wait. Only the disposable browser context accepted the local certificate. |
| Pair a second home | 2.95 | Opened for one minute, joined the explicit loopback address as `peer`, compared the numbers and the peer's name and address before approval. Includes a 1.6 s pause. Declined device trust and closed pairing. |
| Start peer, check status, reopen Home | 0.23 / 0.007 / 0.55 | Peer connected. Home showed two machines online and one with an agent. |
| Stop peer, then `agora down` on host | 0.11 / 0.33 | One agent kept running. |
| Restart host and list agents | 0.67 / 0.007 | The same agent returned idle. |
| `agora down --agents` | 0.55 | Both services and the test agent stopped. |
| Manual removal | 0.07 | Checked all six release homes, repeated shutdown, deleted the temporary program and checked PATH without its directory. The settings file remained. |

## Other checks

- With a test listener occupying the explicit port twice, the release pointed to `hub/ca.pem` in 0.024 and
  0.025 s. After the port was freed, startup took 0.60 and 0.42 s. The debug build at `c1177375d` with
  F518420 correctly named the busy address in 0.039 and 0.048 s and started after release in 0.66 and 0.65 s.
- Two separate worktree attempts in a plain folder took 0.007 s each on the release, and two in a repository
  before its first commit took 0.015 s each. The debug build identified the missing checkout and missing first
  commit separately both times. The failed launcher case above took 0.046 and 0.026 s on the release.
- The [install guide](../guides/install.md) was read for the installer, login registration, desktop installation
  and profile edits. Those steps were skipped. No personal service, desktop app, account, keychain, firewall,
  LAN discovery or system permission setting was used as a test fixture.
