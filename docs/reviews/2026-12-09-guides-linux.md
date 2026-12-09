# Linux newcomer walk (t-5256)

The [install guide](../guides/install.md) and [add-a-machine guide](../guides/add-a-machine.md) were followed in two pairs of fresh
x86-64 containers. Ubuntu was set up for this computer only, then opened to its private network. Debian was set up to let another
machine connect from the start.

## Setup

- The terminal pass used a release build from `d131646704882ea4963670d16d0f62cf4db3a92b`. The browser pass refreshed the
  release build to `09d456bc79d56ef6f98fe3584091328ca8440b5a` for the first-screen address-card change (t-5296) and the pairing
  entry on the Machines page (t-5295). Both report 0.3.63. Each build embedded its web bundle and included `agora-fake-agent`.
- The images were Ubuntu 26.04.1 LTS (`sha256:a8417def3fc37c2d8cf513fe69ef871d415a45a27847779fae461c5047710edd`) and Debian
  13.8 stable (`sha256:a32b8984739287d78c4783b0825bdaaad187d157b16a98e0c0c5e5f2675d81fa`). They started without Agora, Rust,
  `curl`, `ssh-keygen` or Git. Agora ran as an ordinary user.
- The prerequisites came from the distro repositories. The containers then used a private Docker bridge with no default route.
  A local HTTP server on the bridge served the installer and the release files, including the latest-version redirect. The
  local installer differed only in its test public key and local transport. It verified the checksum, binary signature and
  signed release manifest before installing.
- The sample workspace was a Git checkout with one commit. A test manifest let the window launch the bundled fake agent.
  No real agent account was involved.

## Terminal pass

These are diagnostic runs ahead of the browser trials. The Ubuntu pass was resumed after the listen command opened the terminal interface
and an early answer at the discovery prompt was rejected. The individual times below came from the command logs. The join and
approval commands overlap.

| Step | Command | Ubuntu | Debian |
| --- | --- | --- | --- |
| Minimal image | `curl -fsSL "$INSTALL_URL" \| sh` | `curl` missing, 0.19 s | `curl` missing, 0.09 s |
| Packages | `apt-get update`, then `apt-get install --no-install-recommends ca-certificates curl openssh-client git` | 53.02 s across the package steps | 12.99 s across the package steps |
| Signature prerequisite | Run the installer after installing `curl` and CA certificates | Reported missing `ssh-keygen` and installed no program, 0.43 s | Same result, 0.19 s |
| Install | Install `openssh-client`, then rerun the installer | Verified and installed in 0.50 s | Verified and installed in 0.29 s |
| New shell | `command -v agora && agora --version` | A new login shell read `~/.profile` and found 0.3.63. An earlier non-login Bash did not read it | Login shell found 0.3.63 |
| Set up the first machine | `agora`, choose 1 and accept agent recovery | 1.45 s, terminal interface. Chose `n` for network access | 1.07 s, terminal interface. Chose `y` for network access |
| Open a window | Quit the terminal interface with `q`, then run `agora web` and `agora hub fingerprint` | Printed a one-time URL and the certificate fingerprint | Same |
| Prepare and start an agent | `agora agent start fake-adapter --cwd /home/you/sample`, then `agora agent list` | Agent listed as running in 0.39 s | Agent listed as running in 0.33 s |
| Enable network access | `agora pair open`, then `agora --listen ADDRESS:7443`, `agora down` and `agora` | The first command explained the loopback binding and gave the address to use. Restart took 1.13 s in the resumed run | Skipped because network access was enabled at setup |
| Discover and compare | `agora pair open` on the first machine and `agora join` on the second | Discovery found the first machine. The fingerprints and six-digit numbers matched in 8.03 s | Found the first machine and both comparisons matched in 7.96 s |
| Start the second machine | `agora`, then `agora status` | Printed that Agora was running and showed the connected machine, 0.61 s | Same, 0.58 s |
| Open from the second machine | `agora web` | Printed its local browser address at `http://127.0.0.1:7480/`. Ctrl+C left Agora running | Same |
| Agent on the second machine | `agora agent start fake-adapter --cwd /home/you/sample`, then `agora agent list` | Running | Running |

## Guide fixes and product findings

- Minimal Linux images need `curl`, CA certificates and OpenSSH before the installer can verify and install. The guide now also
  gives the installer's PATH recovery step and distinguishes headless CLI startup from desktop startup.
- Discovery asks to compare a fingerprint before pairing shows a number. An early answer at that prompt said to look at both numbers.
  The same message serves several confirmations, so the English and Turkish lines now ask the reader to reread the question.
- On the Ubuntu pair, after a restart with `agora --listen 172.18.0.2:7443`, `agora web` printed
  `https://localhost:7443/#code=…`. A GET on localhost failed with curl exit 7. The selected listener returned 200 with
  the test CA. t-5316 fixed the URL separately in `993b494bf` and replaced this walk's interim workaround in the guide.
- The updated browser trust instructions from t-5281 refer to **Settings > Devices and trust**. The Linux guide changes build on those edits.

## First agent in the window

Chromium ran in the first machine's network namespace. The clock starts when the first fresh container is created and stops when
the fake agent in the window answers `cwd`. It includes fetching the Linux prerequisites, installing Agora, setting up the sample
workspace and fake agent, signing in and trusting the browser. The already-pulled images and the release build are outside the
timing. These are scripted walkthroughs. M4.4 still calls for measurements with people.

| Step | Ubuntu 26.04 | Debian 13 |
| --- | --- | --- |
| Install the prerequisites and Agora | Agora installed at 33.44 s | Agora installed at 14.21 s |
| Open the window | After setup and `q`, open the one-time address from `agora web` | Same |
| Verify the first screen | Home opened straight away with **Start an agent** and **Add a machine**. The first machine listened on loopback | The address card appeared. Its CA fingerprint matched `agora hub fingerprint` before **Confirm** |
| Trust the browser | Choose **Start an agent**, select the folder, compare **Settings > Devices and trust** with `agora node trust --from-hub`, then confirm | Same |
| Start the fake agent | Return to **Home**, start the agent and send `cwd`. It showed **Idle** and answered at **41.42 s** | Same, at **19.37 s** |
| Let the second machine join | Enable the network listener and restart. Use `agora pair open` on the first machine and `agora join` on the second | Choose **Back to Home**, **Machines**, **Add a machine** and **Allow a new machine to join**. Use `agora pair status` for the short fingerprint and `agora join` on the second |
| Compare the number | The terminal showed the same number. Approved there after comparison | **Review** opened the full request. The number matched, then **Numbers match…** and **Yes, the numbers match** let the new machine join |
| Verify the second machine | `agora status` showed it connected. The fake agent ran by 102.06 s from the start | The window showed it **Online**. The fake agent ran by 38.63 s from the start |

The final runs started from fresh containers after adjusting the driver to return from Settings and from the agent's own view.
These are also explicit steps in the guides. The headless containers exercised terminal startup and the browser window.
The optional desktop installers, login services and standby takeover were outside the timed run.

## First-screen captures

- Ubuntu, listening on this computer only. [Dark](../screenshots/guides-linux-2026-12/ubuntu-first-dark.png) ·
  [Light](../screenshots/guides-linux-2026-12/ubuntu-first-light.png)
- Debian, with network access enabled. [Dark](../screenshots/guides-linux-2026-12/debian-first-dark.png) ·
  [Light](../screenshots/guides-linux-2026-12/debian-first-light.png)
