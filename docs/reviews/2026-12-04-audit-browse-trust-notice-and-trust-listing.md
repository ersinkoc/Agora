# Evidence audit of 2026-12-04: Browse's machine-trust notice (96c65dee1) and `agora node trust --from-hub`'s listing (1363a5a61)

Date: 2026-12-04

## Who read what

Assigned by blackview/agent-113, who set the claims (adding that a forged or stale signature must land on the notice). Read by
blackview/agent-86, which wrote neither commit:
- 96c65dee1, "Browse gives the machine-trust notice a folder choice gives" (RM-26): `apps/web/src/components/StartAgent.tsx`
  `look()`, with `net/directory.ts` and the node's check of a folder command (`grants.rs` `directory_action`);
- 1363a5a61, "`agora node trust --from-hub` lists an endorsed device as trusted for now, not untrusted" (t-979 F5):
  `crates/agora/src/trustcli.rs`.

Read only. A finding would have needed a runnable proof on unmodified `main`; none was found.

## 96c65dee1: Browse and the trust notice

| Claim | Holds | Evidence |
|---|---|---|
| Every way a person picks a folder on a machine says the machine does not trust this browser yet, before anything is listed, opened or started there | yes | The start window is the only caller of `directoryList` and `directoryInspect` in the web. A typed path or a chosen one goes through `choose()`, Browse through `look()`; both map `approval.signature_invalid` to the notice (`directoryReasonKey`), the same words, the command that fixes it, and the ask-another-device button where it applies. The node lists or inspects nothing before the signature holds (`directory_action`, where the hub's commands enter the node); a hub without a grant never gets past it. |
| A forged or stale signature lands on the notice, never a silent retry | yes | The node answers every bad authorization the same way, `approval.signature_invalid` with `approval_id: directory`: no signature, a malformed one, an expired one (`expires_at_ms` past or more than 5 minutes ahead), or one that does not verify. `look()` then closes Browse and shows the notice; nothing is asked or sent again by itself (the test checks that no approval is asked), and a new look clears the notice only to show it again if it still holds. |
| The notice cannot be skipped by going straight to an address | yes | It is the window's reading of the node's refusal, not a gate in the window: whatever the window does, the node refuses the listing without a trusted signature. |
| It names the right machine | yes | The notice names the machine the window is pointed at (`machineLabel` of `node`), the one the refused command went to. A look for a machine the window has since left is dropped (`lookGen`). |

**Residual.** An expired signature (a browser clock far off) gets the same words as an untrusted browser, so the person is told to trust
a browser that may already be trusted. The words are wrong in that case, but the refusal is still a refusal. Not a security defect.

## 1363a5a61: the `--from-hub` listing

| Claim | Holds | Evidence |
|---|---|---|
| The listing shows only what the hub may know | yes | It lists the hub's registered devices (name, person, registration time, key) and this machine's own standing for each. The time an endorsed device's trust here ends comes from this machine's own file, never from the hub. |
| Nothing listed is trusted without the person's explicit local confirmation | yes | A device is trusted only by a yes typed on this terminal to the question asked after the list, or by `--yes` naming each device's whole fingerprint (`--fingerprint`, matched exactly, 24 characters); other people's devices need `--yes`, `--fingerprint` and `--include-others`. With nobody to ask (no terminal) nothing is trusted, and the exact command is printed instead. A device whose registration does not verify is listed apart and never offered. |
| A hub cannot make a device look like an already trusted one | yes | "Endorsed" (trusted here for now) needs this machine's own file to hold that device id with **the same key** and a live endorsement chain (`device_trust::alive`); "already trusted" needs the same key with no end. A hub that lists a known name or id with another key gets `Replaces`, only offered with `--replace`. Names and persons are the hub's text and are cleaned of anything that could move, hide or reorder text and cut to 40 characters (`device_lines`); ids are refused unless plain (`valid_device_id`). The fingerprint on its own line is computed here from the key. |
| An endorsed device listed as trusted for now is never shown as untrusted, and one whose endorsement ran out is | yes | The new `Standing::Endorsed(until)` is taken only while the endorsement and its endorser's hold at the time of the listing; otherwise the device is `New`. A yes trusts it with no end, as for the others, under its own heading saying so. |

## Findings

None.
