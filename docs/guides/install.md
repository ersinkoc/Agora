# Install Agora and open it

From nothing to the Agora window on one computer, in about five minutes. You need a terminal: Terminal on macOS, any terminal on
Linux, PowerShell on Windows. You do not need administrator rights.

## 1. Install the program

**Linux and macOS:**
```
curl -fsSL https://raw.githubusercontent.com/ersinkoc/Agora/main/install.sh | sh
```
**Windows (PowerShell):**
```
irm https://raw.githubusercontent.com/ersinkoc/Agora/main/install.ps1 | iex
```

You see:
```
Downloading agora 0.3.52 for x86_64-unknown-linux-gnu
Checksum and release signature verified
Installed /home/you/.local/bin/agora (agora 0.3.52)
Added /home/you/.local/bin to PATH in /home/you/.bashrc
Next: run 'agora' to set this machine up (it asks whether to start agora when you log in).
Open a new terminal (or run: export PATH="/home/you/.local/bin:$PATH") to use agora.
```
On Windows the program goes to `%LOCALAPPDATA%\Programs\agora`, and the line says `Added ... to your user PATH`.
The installer checks the download's checksum and the release signature before it changes anything. It never stops an Agora that is
already running.

**Open a new terminal** so that `agora` is found.

## 2. Set up this machine

If you already have a project in Git with at least one commit, open its checkout in your terminal so it appears under **Known
folders** when you start an agent. You can also run this from any folder and choose a working folder later. Type:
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

It says `Saved in /home/you/.agora/machine.toml.`, `Starting the hub…` and `Starting the node…`, and asks one last question (on
Windows, macOS, and Linux with systemd):

- `Start Agora when you log in? [Y/n]`: Enter (yes) starts Agora at every login, for you only, and says what it registers. Answer
  `n` to start it yourself with `agora` each time (`agora service install` sets it up later).

Then your browser opens the window, already signed in.

On a computer with no screen (an SSH session, a server) nothing opens. Instead you see a line such as
`Open this address in your browser to sign in (it works once, for 10 minutes; ...): https://localhost:7443/#code=...`.
Open it in a browser on that computer, or see [Reach your Agora from a phone or another city](remote-hub.md).

**Windows:** the first time Agora listens on your network, Windows Firewall asks once. Allow it on private networks, or your other
machines cannot reach it.

## 3. The first look at the window

1. **The browser warns about the certificate.** Agora made its own certificate, which your browser does not know yet. Proceed
   past the warning only for the `https://localhost` address that `agora` opened or printed on this computer. For access from
   another device, follow [Reach your Agora from a phone or another city](remote-hub.md).
2. **A card says "Confirm your Agora's address"**, with a name, an address and a certificate fingerprint. Run `agora hub fingerprint`
   in a terminal on this computer and compare its CA fingerprint with the one in the card. Choose **Confirm** only if they match.
   Your machines use the confirmed address to find your Agora again if its address changes. Keep Agora's CA out of your system's
   trusted certificates.
3. **Home** says "Your machines are ready. Start the first agent." with **Start an agent** and **Add a machine**. Your
   computer is listed on the left under **Agents** with a green dot.

Next: [Start an agent](add-an-agent.md).

## Every day

- `agora` opens the window again (it starts Agora first if it is not running).
- `agora status` says what runs: the hub, the node, their versions and addresses, and how many agents run.
- `agora down` stops Agora on this machine. Agents whose terminals Agora keeps open continue running and return to the window the
  next time you run `agora`, including on Windows. Use `agora down --agents` to stop the agents too.
- **To restart Agora** (after `agora --listen`, or an update): `agora down`, then `agora`. On Linux with the login service, restart
  the service instead: `systemctl --user restart agora-hub agora-node` (only `agora-node` on a machine that joined another's hub;
  add `agora-standby` where the machine keeps a standby copy of the hub). The agents keep running and the restarted node takes them
  up. Do not use `agora down` and `agora` there: `agora down` ends the service's own process, so the service stops, and `agora` then
  runs Agora outside it until the next login.
- `agora doctor` checks everything Agora needs and says what is missing. Start here when something is wrong.
- Closing the browser changes nothing: Agora and your agents keep running.

## If something goes wrong

| You see | Do |
| --- | --- |
| `agora: command not found` (or "not recognized" on Windows) | Open a new terminal. If it is still missing, the installer's last line says which folder to add to `PATH` |
| `error: ssh-keygen from OpenSSH 8.1 or newer is needed ...` | Install or update OpenSSH (on Windows: Settings > System > Optional features > OpenSSH Client), then run the installer again |
| `error: run this as the user who will use agora, not as root ...` | Run it without `sudo` |
| `error: this Linux uses musl libc (Alpine?) ...` | There is no release for it; build from source (`cargo build --release -p agora`) |
| The browser does not open | Run `agora web`: it opens it, or prints the address to open |
| The sign-in address says the code is used or expired | Run `agora web` again for a new one (each works once, for 10 minutes) |
| `agora status` says the hub or the node is not running | `agora doctor`, then look at the log it names (`~/.agora/logs/hub.log`, `node.log`) |
| Windows: `agora` stops working some time after installing | Windows Defender may have quarantined `agora.exe`. See "Windows Defender" in [Get started](../getting-started.md) |
