# The words of the public-name card (ADR-0067 Amendment B, t-15510). They load with the card itself, which opens only where the
# machine that runs your Agora takes this change from the window, so the sign-in screen does not carry them (docs/design/performance.md).
reach-proxy-hint = Let a proxy in front of your Agora, such as a tunnel, answer to one public name. This device signs the change, and it happens on the machine that runs your Agora.
reach-proxy-cli-only = To let a proxy in front of your Agora answer to a public name, run `agora remote proxy --trust-header HEADER --host NAME` on the machine that runs your Agora; `agora remote off` turns it off. That command also removes the tailnet names Agora set and can turn off its Tailscale Serve rule, so check your other ways in first.
reach-proxy-host = Public name
reach-proxy-header = Header with the visitor's address
reach-proxy-tunnel = Lines for cloudflared
reach-proxy-tunnel-hint = If the proxy is a Cloudflare Tunnel, put these lines in the settings of `cloudflared` on the machine that runs your Agora, below its own tunnel and credentials lines. The header it sets is `CF-Connecting-IP`. Set up a sign-in at Cloudflare for this name first (Cloudflare Access).
reach-proxy-warning = Anyone who knows this name can reach your Agora's sign-in page, unless the proxy asks for a sign-in of its own first. Your screen password is still needed to get in.
reach-proxy-ack = I understand
reach-proxy-turn-on = Answer to this name
reach-proxy-turn-off = Stop answering to { $host }
reach-proxy-done-on = Your Agora now answers to { $host }.
reach-proxy-done-off = Your Agora no longer answers to a public name.
reach-proxy-set = A proxy is already set up on that machine, so nothing was changed. This card reads the settings again.
reach-proxy-cli = This proxy was set on that machine in a way the window cannot change (more than one name, a proxy address, or a settings file that cannot be read), so change it there with `agora remote off`. That command also removes the tailnet names Agora set and can turn off its Tailscale Serve rule, so check your other ways in first.
reach-proxy-err-host = "{ $host }" is not a public name. Use a name such as agora.example.com, without https:// or a port.
reach-proxy-err-header = "{ $header }" cannot carry the visitor's address. Use a plain header name that the proxy always sets itself.
reach-proxy-err-password = Set a screen password first. Without one, no public name is answered.
reach-proxy-err-changed = The proxy settings on that machine do not match this request or cannot be read, so nothing was changed. Check them on the machine that runs your Agora.
reach-proxy-err-busy = Another change to the proxy did not end in time. Nothing was changed; press again to sign a new change.
reach-proxy-err-unsaved = That machine could not write the change in its own record, so nothing was changed.
reach-proxy-lost = No answer came, so the public name may have changed. This card is read again; look there before you press again.
