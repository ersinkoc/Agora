# Release redirects on Linux

23 December 2026 · t-10322 · gmktec-ubuntu · Linux x86-64

The released 0.3.93 CLI and the installer from tag v0.3.93 both followed a
local HTTPS repository move. Only the installer required the redirect chain
to stay on HTTPS. The updater and hub change for t-10322 follows this measurement.

## Scope

All service endpoints listened on loopback with ephemeral ports. The old
repository answered with a 301 to a new host name and path. The destination
answered with a 302 to a local asset or release tag. Each trial used a new
temporary home, data folder and program directory. The TLS certificate was
local to the fixture. The release key was unchanged. No account, external
repository, running node, hub, service installation or actual transfer was
involved.

A copy of the installed binary reported 0.3.93. Its SHA-256 was
`1a59fd746a99186238ce033927d9ba8e8d3f1795469931f2b54abe937efaa7f0`.
The supplied public release manifest and program signatures both verified
with the tag's public key before testing. The manifest matched the copied
program and its published checksum. Manifest SHA-256 was
`3ed14fc6e259ed3855a07e69735f800eb654083a45a89943e0ff649d2fe22d96`.

## Results

| Input | CLI | install.sh |
| --- | --- | --- |
| HTTPS, latest points to 0.3.93 | Current version, exit 0 | Installed verified program, exit 0 |
| HTTPS, explicit 0.3.93 | Signed check and replacement both exit 0 | Covered by latest |
| Mismatched manifest signature | Check and download exit 1, original untouched | Exit 1, nothing installed |
| Mismatched program signature | CLI uses the signed manifest's digest | Exit 1, nothing installed |
| HTTP final destination with authentic files | Latest, signed check and replacement exit 0 | Exit 1, refused before fetching the HTTP target |

The unversioned CLI check ends at discovery for the current version. The
explicit version exercised the signed manifest separately. The successful
download replaced the scratch executable with an identical verified copy.
These results cover a same-version reinstall on Linux. They do not prove
a version transition, the behavior of 0.3.83 named by the original card,
other platforms or the behavior of the live hosting service.

A valid signature verifies the release contents. It does not show that the
connection stayed encrypted. The follow-up change for t-10322 restricts network
redirects to the configured transport policy and preserves explicit local
release folders without redirects.

## Repeat with the updated CLI

On 23 December the same 12 trials ran with a Linux debug build from
`bb9f8f66d` plus the t-10322 updater change. The release files, public key
and installer stayed the same. Each replacement started with a fresh copy
of the debug build and ended with the published program digest above.

| Input | Updated CLI | Unchanged installer |
| --- | --- | --- |
| HTTPS across hosts | Discovery, signed check and replacement passed | Installed |
| Mismatched manifest signature | Check and download refused, original untouched | Refused |
| Mismatched program signature | Separate signature used only by the installer | Refused |
| HTTP final destination | Discovery, signed check and download refused | Refused |

In each HTTP refusal the fixture saw exactly two HTTPS requests and zero
requests at the HTTP destination. Each command exited 1. In two additional
trials an explicitly selected `file://` folder supplied the signed release
for a check and a replacement. Both exited 0.
