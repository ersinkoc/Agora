# Reach your hub from a phone or another city

Part of the [guides](README.md). Set up Agora first ([Install Agora and open it](install.md)).

ADR-0067 rungs 3 and 4. This guide puts Agora on a server (a VPS with no screen) and opens it from your phone or laptop. Three ways are
described (the third, a tunnel, is section C). **Use Tailscale if you can**: only the devices of your tailnet (yours, and anyone you shared the machine or tailnet with) can reach
the hub. A plain public address works too, but then anyone on the internet can reach it and only the screen password and the
certificate protect it.

**Using the desktop app?** [Connect the desktop app](install.md#connect-the-desktop-app) with **Get it from this address**
or paste the certificate printed by `agora hub ca`. Before connecting, compare the fingerprint in the app
with `agora hub fingerprint` on the machine that runs your Agora.

Set a screen password with `agora password set` before you allow access from outside. When you sign in from
another machine with a code, enter both the code and the screen password.

## Sign in by asking the owner

Use this to open your own account on a second device. The new browser signs in as the owner who approves it.
To give someone else their own account, follow [Work as a team](team.md).

1. On the new device, open the address of your Agora and choose **Ask the owner to approve this browser**.
   Leave the page open. It shows a six-digit number.
2. In a window where you are already signed in as the owner, find **A browser wants to sign in**.
   Compare all six digits with the new browser. If the windows show a fingerprint, compare that too.
   Choose **Deny** if anything differs or you did not start the request.
3. If both screens agree, choose **Numbers match…** and confirm with **Yes, they match** when prompted.
   The new browser opens your account automatically.

When the new browser supplies a device key and the card shows its fingerprint, a trusted device can also offer
**Also trust it on my machines**. It starts unchecked. Select it only if the fingerprints match and you want the new browser to
approve actions on your machines.

If the request expires or is denied, choose **Ask again**. If you have no signed-in window, choose
**Use a code instead** and run `agora hub login` on the machine that runs your Agora.

## Check the address and open it on a phone

As the owner, open **Settings** → **Sign-in and lock**. Find **Reach from anywhere** below
**Where you're signed in**.

- **Screen password** shows whether you have set one. **Listening on** shows the address and port in use.
- **Tailscale** shows the sign-in status. **Tailscale address Agora set up** shows the name and port
  Agora configured. **Public names** lists the names configured for a proxy.
- Under **Open it from another device**, check the address next to the QR code. Scan it with your phone
  and sign in. For a Tailscale address, connect the phone to the same tailnet first.

You can also scan the QR code under **Settings** → **Devices and trust** → **Add a device**.
On the other device, choose **Ask the owner to approve this browser**. Compare the number shown there
with the request in your current window before approving it.

The QR code contains the address of the current window, without the page path or sign-in details.
If you opened the window at `localhost` or `127.0.0.1`, there is no QR code. Open the window at the
address your phone can reach, then return to the card.

**Open to the internet** warns that Tailscale Funnel is on. **Another Tailscale rule** means a rule
you set up separately uses the same port.

If the card is read-only, follow section A to set up Tailscale on the server.
If it offers **Turn on Tailscale access**, choose it on a trusted device.
The device signs the change and the machine running the hub checks it. Wait for the address to appear.
**Turn off Tailscale access** removes the access set up here. If the change fails, check the
screen password, Tailscale sign-in and port availability before trying again.

The button is on this card, under **Settings** → **Sign-in and lock** (not under **Devices and trust**, which is where the
**Add a device** QR code is). It appears only when all of this is true:

- the machine that is running the hub is also the machine this window talks to, that is, the hub's own machine;
- you have set a **Screen password** first (the card says so until you have);
- the machine's policy allows it. It does by default; a `remote.from_window = off` line takes the buttons away. Then use the
  terminal steps in section A.

## What you need

If you are connecting from Windows to a Linux server, open PowerShell and run `ssh user@server` with your own login
and server name. Run the server commands in that SSH session. In particular, `sudo loginctl` in section B configures
the Linux server. For a hub on your Windows computer, use [the local network steps](add-a-machine.md#1-let-your-agoras-machine-listen-on-your-network)
for access from the same network.

- A server you can reach by SSH (Linux, with `systemd`; the commands below are for it), and the `agora` binary on its `PATH`.
- For the Tailscale way: Tailscale installed and signed in on the server and on your phone or laptop (`tailscale up`), with
  MagicDNS and HTTPS certificates turned on for your tailnet (the Tailscale admin page, DNS tab).

## A. Server and Tailscale (recommended)

The hub stays on the server's own loopback address. Tailscale gives it a real HTTPS name, so there is no certificate warning.

1. **Start Agora on the server**, from an SSH session:
   ```
   agora --ui none
   ```
   On the first run, answer `1` ("Start Agora here"), then `n` to "Let other machines of yours connect?" so the hub listens on
   this machine only. Choose whether to bring agents back after a restart and whether to start at login when prompted.
   `--ui none` starts the hub and the node without opening a window.
2. **Set the screen password** (it asks twice and shows nothing as you type; at least 8 characters):
   ```
   agora password set
   ```
   It prints `Screen password set. A sign-in from another machine now needs it; ...`.
3. **Turn on the Tailscale way in:**
   ```
   agora remote tailscale --serve
   ```
   It prints the names it added to the certificate and the address to open. Use the address from your own terminal.
   ```
   Open Agora from a phone or laptop on your tailnet at https://myserver.tail1234.ts.net:8443/ (sign in with a code and the screen password).
   ```
   `--serve` publishes the hub with `tailscale serve` on HTTPS port 8443 (`--port N` for another). Agora adds that one rule and
   remembers it; it never changes your other `tailscale serve` rules, and it stops with `remote.serve_port_in_use` if the port is
   already yours. If Tailscale is not installed or not signed in, it says so (`remote.tailscale_missing`,
   `remote.tailscale_logged_out`) and changes nothing. If it waits for you to allow HTTPS on your tailnet, open the link
   `tailscale serve status` shows once and run it again.

   The hub limits how fast live connections (the window's WebSocket) may be opened: one address may open 30 at once, then one every
   2 seconds, and the whole hub 300 at once, then ten a second; past that it answers `429 ws.rate_limited` and the window tries
   again by itself after a short wait. `tailscale serve` sets no address header, so everyone who comes through it counts as **one**
   address: many windows behind it share those 30 and the one-every-2-seconds refill (a hub restart makes them all reconnect at
   once, and a few may wait a few seconds). The same holds behind a tunnel or proxy that sends no visitor address (section C names the
   header that gives each visitor their own). The hub's own machine is never limited.
4. **Get a sign-in code** on the server: `agora hub login` prints `Sign-in code for the web app: ... (valid for 10 minutes).`
5. **Open the address on your phone** with Tailscale on. Enter **Code** and **Screen password**, then choose **Sign in**. Add the page to your
   home screen if you like.

Run `agora remote status` on the server. Check that the first line shows a loopback address such as
`127.0.0.1:7443`. Look for these lines in the output.
```
This machine: reachable.
Local network: not reachable.
Tailscale: reachable.
…
Tailscale serve: https://myserver.tail1234.ts.net:8443/
Public internet: not reachable.
Screen password: set.
```
If Tailscale Funnel is on (it puts something on the whole internet), `agora remote status` says `Public internet: reachable through Tailscale Funnel` and `agora doctor` warns; turn it off with `tailscale funnel reset`.
`agora doctor` checks the same things: Tailscale answers, a password is set while a way in is on, and the hub's certificate names
the tailnet name (a new name reaches the running hub's certificate within a few seconds).

Without `--serve`, `agora remote tailscale` only adds the certificate names. To connect another machine directly,
use the tailnet address from `tailscale ip -4` in [Add a machine](add-a-machine.md). Follow the restart and
`agora pair open` steps there before running `agora join` on the other machine. Avoid `0.0.0.0` on a public server.

**Turn it off:** `agora remote off` removes the names from the list (the certificate drops them the next time the hub starts) and
removes the one serve rule Agora added. A rule you changed or added yourself, on that port or any other, is left exactly as it is.

## B. Server and a plain public address

Use this only when Tailscale is not an option. Anyone on the internet can reach the hub's port and try a code and a password;
what stops them is the screen password (slow hash, growing lockout, audited) and the sign-in code. The certificate is the hub's
own, so a browser warns: open the certificate in the browser's warning (its certificate viewer lists the hub's certificate and,
above it, the hub's certificate authority), check that authority's SHA-256 fingerprint against `agora hub fingerprint`, and accept
it for this address. Do not add the hub's certificate authority (`ca.pem`) to the device's trusted certificates to silence the warning: the
device would then take it for every site, not only the hub (T85 in the threat model). Where Tailscale is possible, section A gives a
certificate browsers trust. It also makes the next opening fast: Chrome and Edge keep nothing from a hub whose warning was accepted
and load the whole window, about 1 MB, every time; the desktop app keeps it either way.

1. **First run, naming the public address and port.** Use the public IP assigned to a network interface on your server:
   ```
   agora --ui none --listen SERVER-IP:7444
   ```
   For IPv6, put the IP in brackets. Answer `1`, then `y` to allow other machines to connect. Choose whether to bring agents
   back after a restart if asked. Agora saves the public address and refuses to start the hub until you set a screen password:
   ```
   Error remote.password_required: No way in from outside is turned on without a screen password. Set one first with `agora password set`, ...
   ```
   A wildcard listen address (`0.0.0.0` or `::`) listens across network interfaces. Agora checks their addresses at startup.
   On a LAN-only server the wildcard can start without this error.
2. **Set the password**, then start for real:
   ```
   agora password set
   agora --ui none
   ```
3. **Keep it running across logouts and reboots:**
   ```
   agora service install
   sudo loginctl enable-linger "$USER"
   ```
   `agora service install` registers a user service for the hub and the node (no administrator rights). On Linux a user service
   only runs while you are logged in unless lingering is on; Agora never turns it on by itself and prints the line to run. If it
   says there is no user service manager in this session, log in again with a normal SSH session (not `su`), or run
   `systemctl --user` once to check it works.
4. **Open `https://SERVER-ADDRESS:7444/`**, accept the certificate warning after checking the fingerprint, and sign in with
   `agora hub login`'s code and the screen password.

The hub checks its network addresses at startup. Run `agora doctor` after a network change and look for a
public address warning. While access from outside is on, `agora password clear` refuses to remove the password.

**Stop listening on the public address.** Plan for an interruption and keep your SSH session open.
`agora remote off` removes managed Tailscale and proxy settings but leaves the listening address unchanged.
To return to local access, run these commands on the server.

```
agora down
agora --ui none --listen 127.0.0.1:7443
agora remote status
```

Check that the listening address is `127.0.0.1:7443`. Check any separate Tailscale or proxy access before clearing the password.

## C. Server and a tunnel or reverse proxy (Cloudflare Tunnel, or any proxy you run)

ADR-0067 rung 4. Use this when the phone or laptop cannot be on your tailnet and you do not want to open the hub's port to the
internet: a connector on the server (for a Cloudflare Tunnel, `cloudflared`) dials out to the provider, and the provider serves
your own host name with a real certificate. **The hub is then reachable from the whole internet at that name.** Read the next
paragraph before you turn it on.

**Put an access layer with single sign-on in front of the host name first. This is strongly recommended.** With Cloudflare, that
is Cloudflare Access: in the Zero Trust dashboard add a "self-hosted" application for the host name and a policy that allows only
your own account. Then only people you named even reach the Agora sign-in page, and the screen password and the sign-in code are
a second lock instead of the only one. Without it, anyone on the internet can try codes and passwords at the hub, held back only
by the lockouts of rung 1. Agora cannot check that you did this; it only says so, every time (`agora remote status`, `agora doctor`).

What the hub does when you turn it on (`agora remote proxy`), and only then:

- It trusts **one** header for a visitor's real address, the one you name, and only on a connection from this machine (the
  connector) or from a proxy address you list. Anyone else's copy of that header is ignored. The proxy must set the header itself
  on every request and overwrite what a visitor sent; never name `X-Forwarded-For`, which proxies append to.
- A proxied visitor is never "the owner at the machine": the screen password and the sign-in code apply to everyone who comes
  through it, and each visitor address has its own lockout and its own limit on opening live connections (without this, they would
  all share one; see the note in A on the limit).
- It answers only the host names you give (and the machine's own loopback names). Another `Host`, or a browser `Origin` of another
  site, is refused (`421` / `403`), the live connection (WebSocket) included.

Steps, on the server (the hub must already run on loopback with a screen password; see A above):

1. **Set the screen password** if you have not: `agora password set`.
2. **Create the tunnel with the provider's own tools** (Agora holds no Cloudflare credentials and does not run `cloudflared`).
   For `cloudflared`, a configuration along these lines points the host name at the hub on loopback. The hub speaks HTTPS with
   its own certificate, which `cloudflared` cannot check, so it is told not to:
   ```
   tunnel: YOUR-TUNNEL-ID
   credentials-file: /home/you/.cloudflared/YOUR-TUNNEL-ID.json
   ingress:
     - hostname: agora.example.com
       service: https://127.0.0.1:7443
       originRequest:
         noTLSVerify: true
     - service: http_status:404
   ```
   Use the port on the first line of `agora remote status`. The window gives the `ingress` lines filled in, to copy: Settings,
   Sign-in and lock, "Lines for cloudflared". Start the Cloudflare Access application for the same host
   name now (above).
3. **Tell the hub to trust it:**
   ```
   agora remote proxy --trust-header CF-Connecting-IP --host agora.example.com
   ```
   The header name `CF-Connecting-IP` is the one Cloudflare documents for the visitor's address. Use your provider's, or your
   proxy's own, if you do not use Cloudflare, and `--proxy-addr IP` (up to 4) when the proxy connects from another machine
   instead of from this one. It prints the names and the header and repeats the Access recommendation. The running hub takes it
   within a few seconds; no restart.
4. **Open `https://agora.example.com/`**, pass the access layer, then sign in with `agora hub login`'s code and the screen password.

`agora remote status` shows `Trusted proxy: on, answers agora.example.com, real address from the "cf-connecting-ip" header` and
the internet warning; `agora doctor` warns every time, fails if the password is missing, and warns if the hub also listens beyond
this machine (start it on `127.0.0.1` so that the proxy is the only way in). **Turn it off:** `agora remote off` removes the trust
(the connector keeps running until you stop it; stop it and delete the Access application too).

**Check it from outside, and know the one gap.** The hub cannot tell the owner's own browser at the machine from a proxy that forwards to `127.0.0.1` with that `Host`, sends no address header and adds no other proxy header (nginx's `proxy_pass` does exactly this unless you set `Host` and `proxy_set_header`): such a request is taken for the owner and is not asked for the screen password. (Only a POST or a WebSocket from the page of the public name is caught, because its `Origin` names the public host; a plain page load carries no `Origin`, so the gap remains there.) A tunnel connector sends the public host name, which is refused the owner's rights, but with any other proxy set the public `Host` and the address header, and after turning it on open the host name from a phone on mobile data to see the sign-in ask for the password.

**With Tailscale serve at the same time.** `tailscale serve` visitors also arrive from loopback, with the machine's `.ts.net` name as `Host`. While the proxy is on, that name is one of the names the hub already answers to (the names `agora remote tailscale --serve` put in its certificate and the host of `<hub dir>/public-url` count as your `--host` names, one list for all three, read again every few seconds), so it needs no `--host` of its own; any other name gets `421`. With `tailscale serve` alone (no proxy), a request from this machine that carries a proxy's headers (`tailscale-*`, `x-forwarded-*`, `via`, …) is judged the same way: a `Host` or `Origin` that is not one of those names gets `421` / `403`, while a request with none of those headers (the window on this machine, `agora` commands, curl) is untouched. A `tailscale serve` rule you made by hand, without `agora remote tailscale --serve`, leaves no name for the hub to know, so nothing is judged there: those visitors are checked only by the screen password, as before. And since `tailscale serve` sets no address header they all share one unknown-address sign-in bucket, as before, and one unknown-address limit on opening live connections (30 at once, then one every 2 seconds).

**A damaged settings file.** If `<hub dir>/remote-proxy` is damaged, a running hub keeps the last good settings, including the Host and Origin checks, until the file is good or removed; a hub that starts with it damaged trusts no proxy and checks no Host or Origin. `agora remote status` and `agora doctor` say so; fix it with `agora remote off` and `agora remote proxy` again.

**What this does not do.** The nodes of your other machines connect to the hub directly with their own certificates; they do not
go through this tunnel, and this guide does not set that up. `agora remote proxy` does not start or stop the connector. (While
the proxy is on, every signed-in window says "Reachable from the internet at …", as the terminal commands do.)

**What a window opened at a way in says instead of failing** (ADR-0067 Amendment A, A6). A window opened at a tailnet (`.ts.net`) name or
at a public name the hub lists cannot reach the hub's own ports and must not hand its name to a joining machine. So its "Add a machine"
steps show `wss://HUB:7443` to fill in with the address the hub listens on (the one `agora hub code` prints) and say why, and a preview
says in words that previews open only at the hub's own address and port, instead of "Previews are not available from this window".

**What was not tested against a real tunnel.** All of the above was tested with a fake proxy: a real `agora` hub process and
real sockets on this machine, with the headers a proxy would send written by hand. Nobody has yet run it behind a real
Cloudflare Tunnel, or behind another real proxy. In particular these are taken from the provider's documentation and not
confirmed: that `CF-Connecting-IP` is set on every request and overwrites a visitor's own copy, that the `Host` that reaches the hub
is the public name (the connector's default), that `noTLSVerify` is accepted for the hub's certificate, and that WebSocket
upgrades and `Origin` pass through as a browser sends them. If your `Host` or `Origin` arrives as something else, the hub answers
`421`/`403` and nothing works, which is the safe failure; capture what arrives before you loosen anything. A phone on a real
mobile network was not tried either.

Not covered here: installing coding agents from the window (ADR-0087).

## If something goes wrong

| You see | Do |
| --- | --- |
| `remote.password_required` | `agora password set`, then repeat the command |
| `remote.tailscale_missing` / `remote.tailscale_logged_out` | install Tailscale / `tailscale up` |
| `remote.tailscale_unreadable (bad_name)` | the machine name Tailscale reports is not a plain `.ts.net` name; Agora does not use it. Rename the machine in Tailscale |
| `remote.tailscale_not_operator` | on Linux, Tailscale lets only root or its operator use `tailscale serve`: run `sudo tailscale set --operator=$USER` once, then the command again |
| `remote.serve_port_in_use` | choose another port: `agora remote tailscale --serve --port 9443` |
| `remote.password_in_use` | Check `agora remote status`. Remove managed access with `agora remote off` and, for a public listening address, follow section B to restart locally. Only then retry `agora password clear` |
| `remote.proxy_header_invalid` / `remote.proxy_host_invalid` / `remote.proxy_addr_invalid` | give a plain header name, plain public host names (no address, wildcard or port) and IP addresses |
| The browser shows `421` / `403` (`proxy.host_not_allowed`, `proxy.origin_not_allowed`) | the name in the address bar is not one you gave `--host`, one of the hub's certificate names or the host of `public-url`, or the proxy changes `Host`/`Origin`; run `agora remote proxy` again with the right name |
| `agora remote status` says the proxy file is damaged | `agora remote off`, then `agora remote proxy` again |
| You forgot the password | Run `agora password set` in an interactive terminal on the server, then sign in with the new password and a fresh code from `agora hub login` |
