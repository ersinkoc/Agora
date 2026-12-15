// ADR-0067 Amendment A3 (t-6760 step 4): turning Tailscale access on or off from the window. A trusted device signs the person's
// decision (`agora-remote-access-v1`, the same bytes as `agora_protocol::remote_access::signed_message`, vectors in
// schema/fixtures/signing/remote-access-v1.json); the hub carries it to the machine it runs on, which checks it again itself.
import { agora } from '../gen/agora';
import { toHex, type Device } from './approval';

const enc = new TextEncoder();

/** How long a signed change stays valid (the machine takes at most 5 minutes). */
export const REMOTE_ACCESS_DECISION_MS = 2 * 60_000;

/** The signed bytes: `agora-remote-access-v1`, NUL, then F(node_id) F(operation) F(port) F(expires_at_ms) F(nonce). */
export function remoteAccessMessage(nodeId: string, operation: 'tailscale-on' | 'off', port: number, expiresAtMs: number, nonce: string): Uint8Array {
  const out: number[] = [...enc.encode('agora-remote-access-v1'), 0];
  for (const x of [nodeId, operation, String(port), String(expiresAtMs), nonce]) {
    const bytes = enc.encode(x);
    out.push(...enc.encode(`${bytes.length}:`), ...bytes);
  }
  return new Uint8Array(out);
}

/** This device's signed decision to turn the way in on (the default HTTPS port) or off on `nodeId`: the `RemoteAccess` to send. */
export async function signRemoteAccess(device: Device, nodeId: string, on: boolean, now = Date.now()): Promise<agora.v1.IRemoteAccess> {
  const expiresAtMs = now + REMOTE_ACCESS_DECISION_MS;
  const nonceBytes = crypto.getRandomValues(new Uint8Array(16));
  const message = remoteAccessMessage(nodeId, on ? 'tailscale-on' : 'off', 0, expiresAtMs, toHex(nonceBytes));
  const signature = new Uint8Array(await crypto.subtle.sign({ name: 'ECDSA', hash: 'SHA-256' }, device.keys.privateKey, message as BufferSource));
  return {
    operation: on ? agora.v1.RemoteAccessOp.REMOTE_ACCESS_OP_TAILSCALE_ON : agora.v1.RemoteAccessOp.REMOTE_ACCESS_OP_OFF,
    port: 0, expiresAtMs, nonce: nonceBytes, signerDeviceId: device.id, signature,
  };
}

/** The locale key of a refusal: a machine's own (`result.refusal`, such as `remote.password_required`) or an error code of the command. */
export function remoteAccessErrorKey(code: string | undefined, rule?: string): string {
  switch (code) {
    case 'remote.password_required': return 'reach-access-err-password';
    case 'remote.tailscale_missing': return 'reach-access-err-missing';
    case 'remote.tailscale_logged_out': return 'reach-access-err-logged-out';
    case 'remote.tailscale_timeout': return 'reach-access-err-timeout';
    case 'remote.serve_port_in_use': return 'reach-access-err-port';
    case 'node.policy_denied': return rule === 'remote_from_window_off' ? 'reach-access-err-policy' : 'reach-access-err-other';
    case 'auth.forbidden': return 'reach-access-err-limited';
    case 'device.signature_invalid': return 'reach-access-err-signature';
    case 'node.offline': case 'node.timeout': case 'remote.not_hub_machine': case 'protocol.capability_missing': return 'reach-access-err-offline';
    default: return 'reach-access-err-other';
  }
}
