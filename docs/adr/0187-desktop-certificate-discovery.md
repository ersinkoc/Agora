# ADR-0187 · Find the hub certificate from the desktop connection screen

Status: Accepted
Date: 2026-12-16
Task: t-8933

The desktop connection screen currently asks the person to paste the hub's CA certificate. The hub already sends its current
public CA after its leaf certificate in the TLS handshake. The connection screen can use that chain to help the person obtain the
certificate before deciding whether to trust it. The comparison and pin follow [ADR-0048](0048-desktop-app-is-a-thin-tauri-shell.md).

## Decision

1. Put the TLS bootstrap handshake shared with `agora join` behind an optional feature in `agora-protocol`, alongside its existing
   dial feature. Both callers use the TLS 1.3 handshake, the leaf-key signature check, the dialled host name check and the two
   existing ten-second limits. The node's pairing exchange, approval, final certificate validation and storage keep their existing
   behaviour. The desktop tunnel opts into the shared feature.
2. The desktop's bundled screen alone can invoke certificate discovery. One explicit action reads the existing TLS chain from the
   typed address. Discovery accepts the leaf and its one public CA, within a 64 KiB limit, verifies the CA's certificate-signing
   usage and validity, and checks the leaf with the same rule as the pinned tunnel. For a typed IP address the leaf can name that IP
   or `localhost`, which the default hub certificate names. The connection ends after the TLS handshake.
3. The form associates the PEM and fingerprint with the address and discards a late result after an edit or a newer request.
   The displayed fingerprint uses the formatter called by `agora hub fingerprint`. The form asks the person to compare it with the
   number that command shows on the hub machine. Their explicit confirmation enables **Connect** for that fetched certificate.
4. **Connect** continues through the pinned tunnel and writes the pin only after a successful pinned handshake. If the certificate
   differs from the remembered certificate for that address, the form calls out the change before the person confirms the new
   fingerprint. The paste option remains available, with help for `agora hub ca` and the default `~/.agora/hub/ca.pem` path.

Verification covers the shared fingerprint vector, the existing join tests, invalid or missing chains, the time and size limits,
address edits and retries, the saved pin, the command's shell-only grant, and confirmation in both themes on the Mac.
