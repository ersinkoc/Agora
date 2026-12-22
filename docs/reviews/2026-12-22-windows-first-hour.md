# First hour on Windows with 0.3.93 (t-13349, 2026-12-22)

## What got in the way

1. **An address in use looked like a missing certificate** (F518340). In two new homes a test listener
   held the explicit loopback port. Setup saved `machine.toml`, then printed “Agora could not start” and
   the path to `hub/ca.pem`. A plain retry gave the same error. Any TCP answer used to skip starting
   the service, so there was no certificate to read. With `db90da225` both attempts name the address
   and suggest freeing the port or choosing another with `agora --listen 127.0.0.1:PORT`.
   Releasing the port and starting again works with the saved settings.
2. **Status called an unrelated listener the Agora service** (F518341). In both homes the release said
   “The Agora service is running (it was not started by `agora`)”. The corrected status says the service
   is not running here and gives the occupied address. This is the explicit address case. Automatic
   port selection already looks for a free port.
3. **A saved address can outlive the service** (F518342). Start, run `agora down --agents`, then give
   the same loopback port to a test listener. With the first fix alone, startup launched the local service,
   waited 20 seconds and pointed to `node.log`. In two trials on each build the times in seconds were:

   | Listener | Startup at db90da225 | Startup with the additional check | Status with the check |
   | --- | ---: | ---: | ---: |
   | Accepts then closes | 20.83 / 21.16 | 0.06 / 0.07 | 0.05 / 0.05 |
   | Accepts and stays silent | 21.11 / 21.05 | 3.06 / 3.06 | 3.10 / 3.07 |

   The additional check runs only when there is no live supervisor lock, the port answers and the saved
   listener matches. A TLS handshake uses this home's certificate authorities and the expected server name.
   It sends no client identity or application data. A server that stays silent past three seconds gets
   the busy-address message. A hand-started service still accepts its local node. A missing or unreadable
   CA, a certificate date problem or a failed reconnect leaves identity uncertain.
   The integration cases include a second home with its own CA, an incorrect server name and a CA bundle.
4. **Separate workspace errors** matched the [Linux findings](2026-12-22-linux-first-hour.md).
   The release printed `directory.git_root` twice each in a plain folder, before the first commit and with Git
   missing from the service's PATH. In Windows builds at `733d6861c` the three messages respectively explain
   how to choose or initialize a repository, make a first commit, or install and check Git.
   An ordinary start without Git worked. `doctor` returned 1 and named the missing program.

## One timed pass

WHITE, Windows x64, signed release from GitHub, separate temporary homes, loopback ports and process-only
environment. The manual [installation steps](../guides/install.md) used the Windows executable,
its checksum and signature. SHA-256 was `32710127e20e7d144a977e4b0898e84cee6135259f59a4d1f816625ef3e40a5d`.
OpenSSH verified the release signature against the repository key. Times include process startup,
with other builds on the machine. Download and signature verification were untimed.

| Step | Seconds | Observed |
| --- | ---: | --- |
| First setup in a private pseudoterminal | 3.43 | Selected 1, local only, automatic return, declined login startup. Used `--ui none --listen 127.0.0.1:PORT` to isolate the session. |
| `agora status` | 0.12 | Both services at 0.3.93 and the local node connected. |
| `agora project init` | 0.18 | Project identity in `Proje Türkçe Iğdır`, with settings under `ev Çığ`. |
| Start a manifest pointing at `agora-fake-agent` | 0.49 | One running agent. |
| Sign in from a fresh headless Chromium profile | 2.63 | Both the agent and the Turkish folder name appeared. The test profile allowed the local certificate. |
| `agora doctor` and `agora update --check` | 0.40 / 1.28 | Exit 0 for each. The check named 0.3.93 as newest. |
| Pair a second home using the explicit loopback address | 2.37 | Compared both numbers before confirming, including a two-second pause. |
| Start and check the second node | 0.26 / 0.10 | Connected under its own name. Stopped in 0.30 s. |
| `agora down` and `agora status` | 0.88 / 0.55 | One agent kept running. |
| Start again and list agents | 2.56 / 0.04 | The same agent returned. |
| `agora down --agents` | 1.12 | Both services and the test agent stopped. |
| Manual removal after confirming shutdown | 0.05 | Repeated the stop, removed the test executable and its process PATH entry, kept settings. The command no longer resolved. |

## Console and limits

In two fresh sessions per shell, Turkish text displayed correctly in the terminal with code page 437.
Windows PowerShell 5.1 corrupted the redirected path in `agora status > out.txt`. The install guide's
`[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)` fixed it. PowerShell 7.7.0 preserved
the path in the file as well as on screen.

The Windows installer and login startup were read only. The desktop app, automatic browser launch,
network discovery, another physical machine, firewall rules, user PATH, registry and certificate store
were outside this run. No running personal service or real agent was used.
