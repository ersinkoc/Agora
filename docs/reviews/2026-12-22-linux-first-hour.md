# First hour on Linux with 0.3.93

22 December 2026 · t-13260 · Ubuntu 26.04.1 x86-64, English, Bash, no display or systemd user session

## What needs attention

1. **Wrong active address.** Hold 7443, accept local setup, release 7443 and run `agora --listen 127.0.0.1:17443 --ui none`.
   The command correctly says “from its next start”. Before that restart, `agora status` says “listens on 127.0.0.1:17443”
   while the node reports a connection to 7444. In two independent repeats a TCP connection succeeded at 7444 and was
   refused at 17443. A person copying the status address cannot connect. The CLI change reads the running service's
   listener record, shows the saved address separately and labels a setting as such when there is no current record.
2. **No next step for a separate worktree.** In a plain directory, a repository before its first commit, and a committed
   checkout without Git on the service's PATH, `agora agent start shell --cwd . --worktree` says “The request was not valid
   (field: directory.git_root).” Each failed twice within 0.01 s. The same command without `--worktree` starts a shell
   without Git in 0.13–0.15 s. The CLI change uses the launching machine's diagnosis to suggest checking the installation,
   choosing an existing repository or starting one, or making the first commit. The window only offers a separate worktree
   after finding a Git root.
3. **Which terminal?** The final installer line already says “Open a new terminal” and prints an export command.
   Following the README straight to `agora` in the same terminal misses the new PATH. The short guides now put the
   terminal step before the command.
4. **Did startup fail?** Accepting login startup without a user service manager gives two long “Could not reach your user's
   service manager” messages, each naming Linux and macOS. Both background services are actually running. First setup now
   gives one explanation that login startup is unavailable and names the command to run next time.

These were still present at `09af7f01b`. The installer and the detailed guide already contained the PATH advice. The service
registration notice still precedes the attempt as required by ADR-0062. Explicit `agora service install` keeps its diagnostics.

## Repeatable checks

The two installs used separate empty homes and the release installer pinned with `--version 0.3.93`. Checksum and signature
verification stayed on. Only installation and update checks had external networking. Each runtime trial used a fresh
network namespace with its own loopback, processes, hostname, home and empty runtime directory. The two-machine trial used
two separate homes and node identities in that namespace. The name `demo` resolved to the test loopback. This tests pairing
and explicit addressing, leaving LAN discovery and firewall behaviour unmeasured. No real agent, account or host service
was involved. Times below are wall seconds for two runs, rounded, with scripted answers.

| Step | Seconds | Observed result and verdict |
| --- | --- | --- |
| Install from the README with the version pinned | 7.75 / 3.70 | Pass. CLI and desktop AppImage installed, PATH lines added in `.bashrc` and `.profile`. |
| Start with `~/.local/bin` absent from PATH | Part of install | Same shell could not find `agora`. Reading the updated profile made `agora --version` work twice. Documentation gap above. |
| Run `agora` in a committed project, choose 1 and local access, accept defaults, press q | 1.73 / 1.87 | Pass with confusing login messages. Includes 0.65 s in the terminal view. Closing the view leaves both services running. |
| Hold 7443 during local setup with `--ui none` | 0.83 / 0.81 | Pass. Automatically chose 7444. The later saved address was reported too soon, as above. |
| Restart on the saved port | 0.34 / 0.33 | Pass. Both services used 17443 after `agora down --agents` and `agora --ui none`. |
| Choose 1 and allow connections in a fresh home | 1.16 / 1.36 | Pass. “Let other machines of yours connect?” is the choice that makes joining possible. |
| `agora project init --cwd .` | 0.03 / 0.01 | Pass. “Project identity” names the folder and explains sharing `.agent-project.json` across copies. |
| `agora agent start fake-adapter --cwd .` | 0.16 / 0.18 | Pass. “Started agent agent-1” followed by “idle” and “running” in `agora agent list`. |
| `agora pair open --minutes 1` and `agora join demo:7443 --id peer` | 1.42 / 1.42 | Pass. Compared the numbers, peer ID and address before approval, including a 1.3 s pause. “1 minutes” corrected in English. |
| Start the joined machine with `agora --ui none` | 0.38 / 0.38 | Pass. Status connected, pairing “Closed to new machines”. |
| `agora update --check` | 1.12 / 0.36 | Pass. “Agora 0.3.93 is the newest release.” |
| `agora down --agents` on peer, then host | 0.11 / 0.10 and 0.51 / 0.41 | Pass. Both supervisors stopped on the host. |

The fake manifest was `~/.agora/manifests/fake.toml` in each test host. It specified `kind = "fake-adapter"`,
`display_name = "Fake agent"`, `version = "1"`, `min_engine = 1` and an `[adapter]` command containing the absolute path
to the test build of `agora-fake-agent` followed by `--adapter`.

## CLI retest

Two rounds with the changed debug build passed the occupied-port sequence, a plain folder, an unborn branch,
a service without Git and a valid checkout. The second round used a fresh network namespace because the test's
own bind to 7443 was still unavailable after the first round. Each round verified the current and pending
addresses in English and Turkish, the configured address while stopped, and the sole active address after restart.
Each of the three refusal cases displayed its own command in both languages and retained exit status 1. In the
missing-Git case the calling terminal still had Git. A regular shell continued to work there, and the committed
checkout with Git started a separate worktree. Setup reported unavailable automatic startup once in all ten homes.

## Released window and removal

Headless Chromium at 1366 × 850 opened the one-use localhost link from `agora web` in the isolated network.
Certificate warnings were skipped in that disposable browser context. We deferred the address confirmation.
A new browser had to be trusted before choosing a folder. The test read the command on that browser's own
device page and ran it on the test host. The joining machine declined the optional device trust prompt.
Each run had one fake agent on the host and a separate peer with no agents.

| Step | Seconds | Observed result and verdict |
| --- | --- | --- |
| First start allowing another machine | 0.96 / 0.94 | Pass. “Starting the local service…” |
| Browser launch through sign-in | 2.06 / 1.89 | “Start an agent” appeared. Overview said “0 agents on 0 machines” alongside “1 machine online”. The count includes only machines with agents. |
| Agents → Add a project → Use this folder | Within the walk | “This device is not trusted by that machine yet.” It named Settings behind a modal dialog. Had to cancel and find Devices and trust, then choose the folder again. |
| Open device settings and run the displayed command | 0.37 / 0.36 | Pass. Scripted time excludes finding the setting or reading the instructions. |
| Reopen Add a project, type a committed folder and add it | 0.46 / 0.27 | Pass. “It is added to your list.” The project appeared with zero agents. |
| Start an agent → Use this folder → Fake agent → Start | 1.29 / 1.41 | Pass. “Idle” and an input to send a message. Includes a 0.38 s pause for a screenshot. The CLI confirmed the adapter was running. |
| Pair, compare both numbers, approve | 1.46 / 1.44 | Pass. Includes a 1.3 s pause. |
| Start peer | 0.38 / 0.39 | Pass. CLI identified the connection as peer. Machines showed “2 of 2 online”. Both shared the test hostname, so both cards said demo. |
| Stop peer and host with agents | 0.21 / 0.11 and 0.51 / 0.61 | Pass. “Stopped 1 agent.” |
| Uninstall from the original two installation homes | 0.006 / 0.016 | Pass. After shutdown deleted both binaries and only the marked installer lines. A new shell could no longer find the program. An unrelated tool, unrelated profile lines and the settings folder remained. |

The initial walk through the installation homes also launched the fake agent twice. One navigation check
looked for the machine ID instead of the shared hostname, and another clicked while leaving the agent view.
The two complete timed walks above used fresh homes, waited for the navigation bar and checked both the peer's
connection and the displayed online count.
