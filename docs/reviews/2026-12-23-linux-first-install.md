# First Linux install of 0.3.95 (t-13678)

On 2026-12-23 all four x86-64 systems reached the browser and showed the fake agent's reply after installing
the prerequisites. None had systemd running. The unmodified base images all stopped before installation.

| Container | Missing tools in the base image | First failure | Installed (s) | Window (s) | Reply (s) |
| --- | --- | --- | ---: | ---: | ---: |
| Ubuntu 24.04.5 | curl, wget, ssh-keygen, git | curl: not found | 0.379 | 4.710 | 5.231 |
| Ubuntu 26.04.1 | curl, wget, ssh-keygen, git | curl: not found | 0.154 | 4.648 | 5.078 |
| Debian 13 | curl, wget, ssh-keygen, git | curl: not found | 0.411 | 4.535 | 5.580 |
| Fedora 45 | wget, ssh-keygen, git | ssh-keygen from OpenSSH 8.1 or newer is needed | 0.535 | 4.974 | 5.493 |

Times are cumulative from invoking the installer in a fresh home. Each row is one observation including scripted
prompt delays and headless browser startup. Ubuntu 26.04 was timed again after an anomalous 11 ms install reading.
Package installation and Internet transfer time are excluded. Alpine uses musl and has no published binary
for this test, as explained in the [install guide](../guides/install.md).

## Procedure and limits

- Followed [Get started](../getting-started.md) as an ordinary user. Added CA certificates, curl, wget,
  openssh-client and git on the apt systems. Fedora had curl already and used ca-certificates, wget,
  openssh-clients and git-core. Without curl on the apt base images the pipe to sh returned zero despite
  the missing command. Check the installed version in a fresh shell.
- Served the published installer and 0.3.95 release files over HTTPS on isolated loopback with a test CA.
  Set AGORA_VERSION and AGORA_BASE_URL to select the release and local mirror. The installer checked the
  checksum and signatures of the program and release manifest with its release key. No unsigned mode.
  This bypassed public hosting, release discovery and Internet latency.
- Used a disposable Git checkout, `agora --ui web`, option 2 and the default restart answer. With
  AGORA_NO_BROWSER set, opened the printed address in headless Chromium on the same loopback network.
  The test browser allowed the local hub certificate. Timed the visible start-agent control, then supplied
  a test manifest for agora-fake-agent, started it via the CLI and prompted it with `hello`. The browser
  displayed `Agent: hello`. No desktop app, real provider, account or service at login was tested.

## Results common to all four systems

| Case | Published installer | Retest |
| --- | --- | --- |
| curl removed after preparation | wget fetched the script and the installer verified and installed the release | Checked the executable exists as well as the exit code |
| Root with default destination | Refused with “run this as the user who will use agora” | No files installed |
| Read-only home | Refused with “not a folder this user may write to” | No files installed |
| Home limited to 12 MiB | “No space left on device” left a hidden partial copy filling the destination | With f6c010ba8 the error remains and the directory is empty. A separate shell test checks that an older program survives |
| Second install after setup without a controlling terminal | Program replaced, then the login prompt failed opening /dev/tty with “No such device or address” (exit 2 on Ubuntu and Debian, 1 on Fedora) | With 92a5c960f the prompt is skipped. With both fixes the complete browser and reinstall run passed, with one PATH entry each in .profile and .bashrc |

For [removal](../guides/install.md#remove-agora) ran `agora down --agents`, removed the program and deleted the two
marked PATH lines. The empty bin folder, a newline in each shell file and the checkout remained. The data folder
`~/.agora` (536 KiB here) retained the machine identity, settings, history and test manifest. Removing the executable
does not erase that data. All test homes were discarded with their containers.
