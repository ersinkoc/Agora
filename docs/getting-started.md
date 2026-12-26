# Get started

Three steps on one machine (Linux, macOS or Windows). The details are in ADR-0062. For a guided walk through each step, with what
you should see, see the [guides](guides/README.md).

On Linux, use your own account with a writable home folder. For the command below you need `curl`, CA certificates
and `ssh-keygen` from OpenSSH 8.1 or later to verify the release. On minimal Ubuntu or Debian systems, ask for
`curl ca-certificates openssh-client`. On Fedora, the OpenSSH package is `openssh-clients`. If you already have
GNU `wget`, you can replace `curl -fsSL` with `wget -O-`. BusyBox's `wget` (Alpine Linux) cannot check where a download
comes from, so the installer asks for `curl` there. Install Git if you want to work in a checkout.
You can start Agora by hand without systemd.

1. **Get the `agora` binary**: `curl -fsSL https://raw.githubusercontent.com/ersinkoc/Agora/main/install.sh | sh` on Linux and
   macOS, `irm https://raw.githubusercontent.com/ersinkoc/Agora/main/install.ps1 | iex` in Windows PowerShell. Either checks the
   release's checksum and signature, installs it for you and tries to add it to your `PATH` (README, "Install a release"). Or download a
   release yourself, or `cargo build --release -p agora`, and put it on your `PATH`.
   After installing, open a new terminal. In Bash or Zsh you can use the default install folder in the current terminal
   with `export PATH="$HOME/.local/bin:$PATH"`. Run `agora --version` to check the installed version.
   In PowerShell, if the installer prints a command starting with `&`, copy the whole line, including the quotes.
   If the download command was missing, the pipe to `sh` can still finish successfully without installing anything.
   To uninstall later, follow [Remove Agora](guides/install.md#remove-agora).
2. **Type `agora`** in a terminal, in the folder of a project if you like (a git checkout there is offered to your agents). The
   first question is:
   ```
   1) Start Agora here: your agents run on this machine and you open them from here
   2) Just this machine, alone
   3) Join an Agora that runs on another machine
   ```
   `1` asks once more whether other machines of yours may connect (`y` makes the hub listen on your network, with this machine's
   name and addresses in its certificate; the default keeps it on this machine only). `2` keeps it on this machine. `3` asks for the hub's address and joins it
   (see [Add a second machine](#add-a-second-machine)). For a new local setup, Agora also asks whether to bring agents back after a restart. Press Enter for yes. Your choices are kept in
   `~/.agora/machine.toml` (readable by you only, never a secret).
   On Windows, the first start on your network shows Windows Firewall's prompt once: allow Agora on private networks, or other
   machines cannot reach the hub. `agora doctor` says whether the firewall lets them in. It reads the stored rules: it does not
   know whether Windows put your current network on private or public, and it does not see another firewall.
3. **Use it.** For choices 1 and 2, `agora` starts the local service and the hub if needed and connects them. Unless you saved a choice,
   it opens the browser on a desktop or the terminal client over SSH or on Linux without a display. You are signed in automatically.
   Use `agora web` to choose the browser for this run (the browser
   warns about the hub's own certificate: accept it for this address after checking the fingerprint, `agora hub fingerprint`, but do
   not add the hub's certificate authority to the device's trusted certificates, which would let it vouch for every site; `agora
   remote tailscale --serve` gives a certificate browsers trust, with no warning; Chrome and Edge keep nothing from a hub whose
   warning was accepted, so they load the whole window, about 1 MB, at every opening, where a trusted certificate or the desktop app
   loads it once); over SSH, on Linux without a display, in CI or with `AGORA_NO_BROWSER`
   set it prints the address to open instead. On a machine that joined a hub elsewhere, `agora web` is `agora panel`: it opens the hub's
   window through this machine's node and runs until Ctrl+C; plain `agora` does the same there when its interface is the browser.
   `agora desktop` opens the desktop app and prints the address and certificate fingerprint for this machine's hub or the one it joined.
   The app tries its saved connection first. If that fails, it shows the saved address and the reason. If the command requested
   a different address or certificate, you can choose to use it instead. With no saved connection, the app fills in the address
   and certificate from the command. Before connecting to the requested hub, check its address and compare the entire fingerprint
   with the one the command printed. Choose **Connect** only if they match. The command passes no sign-in code.
   Sign in as you would in the browser. If the app is missing or cannot start, the browser opens instead.
   If the app is missing, the command also tells you where to get it. `agora doctor` says whether the app is installed.
   `agora --ui web|tui|desktop|none` opens that once; add `--save` to make it what plain `agora` opens from now on.

## Start your first agent

Choose **Start an agent**, select the machine and working folder, pick an installed agent and choose **Start**. To try
a terminal without a coding agent, choose **Shell**. A shell runs commands directly. For a coding agent, wait for
its input box and ask it to describe the folder. See [Start an agent](guides/add-an-agent.md) for the trust check
and [the first message](guides/add-an-agent.md#the-first-message) if you started a Helper.

## Open it from your phone, or run it on a server

`agora remote tailscale --serve` (after `agora password set`) gives the hub a Tailscale address for your phone, and a server with
no screen runs it with `agora --ui none`. The steps, for a VPS with Tailscale or with a plain public address, are in
[docs/guides/remote-hub.md](guides/remote-hub.md).

## Add a second machine

On the machine that runs the hub, open it for new machines, then on the new machine type the hub's address and compare one number:

1. **On the hub's machine:** `agora pair open`. It says "Your Agora is open for new machines for 10 minutes" and what to type next, and stays on your screen to
   answer. What it tells you to type is an address the hub listens on and its certificate names (and the others it also answers at); the certificate's names
   (such as this computer's name) are listed as names that may also reach it, depending on your network. A hub that listens on this computer only (`127.0.0.1`,
   when you answered no to "Let other machines of yours connect?") says that another machine cannot reach it and how to change that: listen on this computer's
   address on your network, for example `agora --listen 192.168.1.20:7443`, then `agora down` and `agora`, then `agora pair open` again. `0.0.0.0:7443` instead
   listens on every IPv4 interface, a public one too if the computer has one. Until then it offers only a join from this same computer. Run it in a terminal: it reads your answer from the keyboard only, never from a pipe or a script. `--minutes N` (1 to 10) opens it for less.
2. **On the new machine:** `agora join`. It listens for about three seconds for a hub that is open for new machines on your network and, when it finds one,
   asks you to compare fingerprints. For example, it may show “Found your Agora "desk" at 192.168.1.20:7443. Its fingerprint is 566A D067 41A8 B995 CD07 C464.” Answer `y` only
   if it is exactly the same as the fingerprint the hub's screen shows (`agora pair open` and `agora pair status` print it). With more than one hub it lists them and asks which one matches; without a
   terminal it stops and asks for the address. If it finds none, give the address yourself: `agora join HUB-ADDRESS`, for example
   `agora join desk.lan:7443` (the hub's name or address on your network, and its port; the port defaults to 7443). Some networks (guest Wi-Fi, some VPNs) do not
   carry the search; the address always works. What is found is only an address to try: nothing is trusted because a hub answered. The machine then joins only a hub whose certificate
   authority has the fingerprint you confirmed. That comparison is what protects you from a machine on your network that pretends to be your hub: the number in the next step
   cannot, because such a machine would simply approve itself. Choice 3 of `agora`'s first
   question asks for the address. The new machine prints one line, for example `Number 482-193. Approve this machine on your Agora: your Agora shows the same number. Waiting for the owner...`, and waits.
3. **Back on the hub's machine** the screen shows `New machine "laptop" (linux, 192.168.1.50) wants to join. Number 482-193.` Approve only if the two numbers are
   the same: look at both, then type `y` and Enter (a key pressed less than a second after the question is ignored). Anything else denies it. (If the hub already has a machine of that name it asks whether to replace it.)
4. The new machine says `Joined. This machine is "laptop"` with the fingerprint of the hub's certificate authority (the one `agora hub fingerprint` shows),
   and keeps its certificate in `~/.agora/link`, as `agora node enroll` does; its private key is made on that machine and never sent. Start it with `agora`.
   After one machine is approved the hub closes itself to new machines again; run `agora pair open` for the next one.

`agora pair status` says whether the hub is open and how many machines wait; `agora pair close` closes it. Nothing is stored on the new machine unless every
check passed: a request nobody approved, a hub that is closed, one that only offers TLS 1.2, or a hub whose certificate does not name the address you typed all
end with "Nothing was saved". The hub puts its own addresses in its certificate (its `--name` values, `localhost`, its host name and the addresses of its network
cards) when it starts and again each time you run `agora pair open`, so a new address (a DHCP change) is picked up without a restart. If it cannot (the system will
not list the addresses), `agora pair open` says so and stays closed: start the hub with `--name ADDRESS` for the address the new machine will use. A hub that listens
on `127.0.0.1` only (the default) names only that. The way with a code and a CA file (`agora hub code`, `agora node enroll`) still works.

Closing or killing the window changes nothing: the hub, the node and your agents keep running. Next time, `agora` only opens the
window again.

- `agora status`: what runs (process, version, address, data folder, connected hub, agents running, log files), and whether the
  hub or the node crashed and was started again. With a hub record it says so (`Saved address: epoch 1, record 3, confirmed by your
  device web-…`). After the owner moved the hub to another machine, a machine that has not reached the new hub yet says
  `following your Agora of epoch 2 (mac), not reached yet: this machine refuses your Agora before it and keeps trying this one`;
  `agora node follow FILE` (the record file the takeover wrote) helps one that cannot find it.
- `agora down` stops the standby if present, then the node and the hub. On Linux, macOS and Windows, agents held by the keeper
  (`agora hold`, ADR-0079) keep running. `agora status` counts them while the node is down and `agora` brings them back into the window.
  Agents running inside the node stop with it. See [which confined agents stay up](guides/keep-confined-agents-running.md).
  **`agora down --agents` ends every agent and closes every open Agora terminal on this machine.** Save your work first.
- If the hub or the node crashes, it is started again 30 seconds later, at most 5 times in 10 minutes; one that stops right
  after starting (its port is taken, its settings are wrong) is not retried, and its log says why. Each is run by a small
  `agora supervise` process that `agora` starts; stopping or killing it stops what it runs too, so nothing is left behind.
- The first run ends with "Start Agora when you log in? [Y/n]" where that is available (Windows, macOS, and Linux with systemd); Enter says yes.
- `agora service install`: start this machine's Agora when you log in (for you only, no administrator rights; it says what it
  registers first). `agora service status` says whether it is set up and running; `agora service remove` stops it and removes it.
  Windows registers a logon task per role (`agora-hub`, `agora-node` or `agora-standby`). It runs with the environment Windows gives you at login (your
  user and system `PATH`), not the `PATH` of the window that ran `install`: a program put on `PATH` only in that window is not found
  by the agents it starts. `install` on a task turned off in Task Scheduler turns it on again and says so. A task of the same name
  that you made yourself (or another tool did) is left exactly as it is: `agora service` neither replaces, starts nor removes it.
  **Windows Defender** may flag `agora.exe` shortly after `agora service install` (seen with 0.3.12; a guess from what the program
  does, not a known-malware match). It can quarantine the file, end the node and remove the login task, so the machine goes offline
  and `agora` stops working. First make sure the file is the release you meant to install (`agora update` checks its checksum and
  signature; a file you copied yourself can be checked with the `.sha256` and `.sig` published beside it). Then it is your choice in
  Windows Security > Virus & threat protection > Protection history: restore and allow that item on this device, or leave it and send
  the file to Microsoft as a false positive. After a restore, run `agora service install` again. Linux writes a systemd user unit per role into
  `~/.config/systemd/user/` (or `$XDG_CONFIG_HOME/systemd/user/`), owner-only, and runs `systemctl --user daemon-reload` and
  `enable`; it never uses root. A user unit runs while you are logged in: to start it at boot without logging in, run
  `loginctl enable-linger` yourself (Agora never does). It needs a session with your user's systemd running (a desktop login, or an SSH
  login while your user manager runs, for example with lingering on; not `su` or `sudo`, and it refuses to run as root); without
  one it says so and changes nothing. It also refuses when systemd would read other files for the same unit (drop-ins such as
  `agora-node.service.d/`), `status` and a repeated `install` name any drop-in added later, and
  `remove` names the drop-ins it leaves. `install` on a unit turned off with `systemctl --user disable` turns it on again and says so.
  Stopping the current node unit with `systemctl --user stop agora-node` leaves the keeper and its agents running.
  Logging out without lingering can end the whole user session, including the keeper.
  A unit of the same name that you wrote yourself is left exactly
  as it is: `agora service` neither replaces, stops nor removes it. Without `systemctl` it is not available.
  On macOS, Agora writes a LaunchAgent per role into `~/Library/LaunchAgents/` (owner-only). If the role is already running,
  it keeps running as before and the entry takes effect at the next login. Otherwise Agora asks `launchctl` to start it.
  Installation refuses `sudo` and needs your login session (over SSH, be logged in at the screen too). The job gets only the full-path
  entries of your shell's `PATH`. macOS may say "Background Items Added" and lists it under System Settings > General > Login Items &
  Extensions ("Allow in the Background"). If you switch it off there, `status` says it is off and `install` says only you can turn it
  on again there; one turned off with `launchctl disable` is turned on again by `install`. A LaunchAgent of the same name that you
  wrote yourself is left exactly as it is. A node that connects to a hub on another machine needs macOS's Local Network permission:
  started by launchd it does not get Terminal's, so allow `agora` when macOS asks, or in System Settings > Privacy & Security > Local
  Network; until then its log says `No route to host` and `agora status` says the node is not connected (and why), not "connected". macOS may ask
  again after `agora update` (the new program is another binary to it; measured with unsigned builds), and `agora update` says so
  when a login service is set up; after you allow it, restart the node once more (the running process keeps failing until then). If it still fails with the switch on, macOS kept a
  stale decision for an earlier program: remove every `agora` entry from that list, restart the Mac, and allow it once more when asked
  (turning the switch off and on does not clear it; measured 2026-12-02). Removing the service stops the supervisor and the node. Agents held by the keeper
  stay up as with `agora down`. On every system a service already set up is
  not registered again by `install` (after moving Agora or for another `PATH`: run `agora service remove`, then `install`). On Linux,
  `install` does rewrite a unit Agora wrote when a newer Agora would write it differently (such as the node's `KillMode=process`, which
  lets agents outlive a service restart): it reloads systemd, never restarts the service, and says to run `systemctl --user restart`. A systemd
  "left-over process" note for the keeper is expected.
- Logs: `~/.agora/logs/hub.log` and `node.log` (renamed to `.1` when over 5 MiB at a start).

Everything works as before by hand too (`agora hub run`, `agora node enroll`, `agora node run`, `agora tui`); `AGORA_HOME` moves
`~/.agora` elsewhere. A machine whose `~/.agora` already has a hub folder or a link made by hand is not taken over yet: `agora`
says so and changes nothing (use a new `AGORA_HOME`, or keep starting it by hand).

## Script agents from a shell

The node's commands also work from scripts on the same machine (the control socket, `--socket PATH` to choose one):

```sh
agora agent prompt agent-1 "fix the failing test" --wait --timeout 600   # sends, then waits for the turn to end
agora agent wait agent-1 --until blocked,idle --timeout 60                # waits for one of these states
agora events --json --agent agent-1                                       # one JSON object per line, until Ctrl-C
```

- `agora agent prompt AGENT_ID TEXT --wait [--timeout SECS]` sends the prompt and waits until the agent leaves Working. An agent that
  waits for you (blocked) is not sent the prompt: the command says `agent.blocked` and exits with 6; `--force` sends it anyway (for
  example to type the answer to a terminal agent's question). The check is the node's agent list just before the prompt goes out, not
  one step with it.
- `agora agent wait AGENT_ID [--until STATE[,STATE...]] [--timeout SECS]` returns as soon as the agent is in one of the states
  (`working`, `blocked`, `idle`, `done`; `exited` waits only for its end). Without `--until`: `idle,done,blocked`.
- Both print `AGENT_ID<TAB>STATE` on stdout (`exited` when its process ended) and say why on stderr when it is not a plain end.
  Exit codes: **0** idle or done (or the `--until` state, working included), **3** blocked (it needs you), **4** exited (stopped,
  crashed, restarted, interrupted or no longer listed; this ends every wait), **5** `--timeout` ran out, **6** prompt refused because
  the agent is blocked, **1** an error (no node, unknown agent, a refusal from the node), **2** a usage error.
- `agora events [--agent AGENT_ID] [--json]` prints a line for each agent when it starts (`present`), then one per change: `added`,
  `state` (with `previous`), `exited`, `running`, `restarted`, `interrupted`, `removed`. With `--json` each line is an object with
  `event`, `agent_id`, `kind`, `state`, `running`, `restarts`, `time_ms` and, for `state`, `previous`; the words are fixed tokens. It runs
  until interrupted, exits with 1 when the node goes away, and with 0 at its next line after the reader did (`| head -1`).

`agora manual scripting` prints this for a coding agent, with the other topics an agent needs to customize Agora for you (`agora
manual` lists them).

The control socket has no event stream, so these commands ask for the node's agent list every 200 ms: a state the agent held for
less than that may not be seen, and `events` lines have no sequence numbers. After a prompt, an agent still showing the state it had
before (its turn too quick to see, or not shown yet) counts as finished after 5 s; a prompt sent while the agent was working (queued, or
typed into its running turn) counts as finished once the agent stayed out of Working for 5 s. An agent whose state Agora cannot
tell (unknown) is waited for until it shows one, so give such waits a `--timeout`.

## Clean up workspaces

An agent started with **Create an isolated working copy** (a git worktree of its own) leaves that folder behind when it ends. The node removes it a day later
when nothing would be lost (no uncommitted change, no commit that is not on another branch or pushed, and no file git ignores other
than build output and caches: an `.env`, a database or a key keeps it; the branch is kept), and keeps the rest. `agora workspaces` lists them with their state (`in-use`, `waiting`, `cleanable`, `left-behind` and why) and size;
`agora workspaces clean --dry-run` shows what would go, and `agora workspaces clean [--older-than 7d]` removes it now. Folders you
selected yourself are never removed. `workspaces.clean = off` in the node policy stops the automatic removal, and
`workspaces.build_output = dist, .venv` names more build output folders to remove from a left-behind worktree besides `target` and
`node_modules` (only ones git ignores and that hold nothing tracked).

## Certificates

Every certificate Agora issues lasts 90 days. A machine renews its own by itself when 30 days are left, while it is connected to a hub that is
up to date, and the hub replaces its own certificate by itself under 30 days left, so there is nothing to do. `agora doctor` shows the days left for
this machine's certificate and for the hub's, and says when a renewal needs you: if it says this machine must join again (the hub no longer accepts
its certificate, or it ended while the machine was off), run `agora hub code` on the hub and `agora node enroll` here with the new code; its agents
and waiting events are untouched. Update the hub before the machines.

## Upgrading the hub, and going back

The hub's database changes shape between some versions, and only forward: a hub binary that finds a database newer than it understands refuses it
cleanly and starts nothing (it never changes the file). The release that adds certificate renewal (ADR-0085) moves the hub database to schema 13, and the one that adds the community theme
catalog (ADR-0113) to schema 15.
Before you upgrade, copy the hub folder (`~/.agora/hub`, or `AGORA_HOME/hub`) or run `agora hub backup`; to go back to an older version, stop the
hub, put that copy back (`agora hub restore`) and start the older binary. Machines keep running through it: they buffer their events and
reconnect.
