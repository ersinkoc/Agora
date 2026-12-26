// ADR-0067 Amendment B (t-15510): the public name of a proxy in front of your Agora, turned on or off from the window. A trusted device signs
// exactly the change (`agora-remote-proxy-v1`, the same bytes as `agora_protocol::remote_proxy::signed_message`, vectors in
// schema/fixtures/signing/remote-proxy-v1.json); the hub carries it to the machine it runs on, which checks it again itself. Only the
// lazily loaded card (ReachProxy) imports this file.
import { agora } from '../gen/agora';
import { toHex, type Device } from './approval';

const enc = new TextEncoder();

/** How long a signed change stays valid (the machine takes at most 5 minutes). */
export const REMOTE_PROXY_DECISION_MS = 2 * 60_000;

/** The signed bytes: `agora-remote-proxy-v1`, NUL, then F(node_id) F(signer_device_id) F(operation) F(header) F(host) F(expires_at_ms) F(nonce). */
export function remoteProxyMessage(nodeId: string, signer: string, operation: 'proxy-on' | 'proxy-off', header: string, host: string, expiresAtMs: number, nonce: string): Uint8Array {
  const out: number[] = [...enc.encode('agora-remote-proxy-v1'), 0];
  for (const x of [nodeId, signer, operation, header, host, String(expiresAtMs), nonce]) {
    const bytes = enc.encode(x);
    out.push(...enc.encode(`${bytes.length}:`), ...bytes);
  }
  return new Uint8Array(out);
}

/** This device's signed change for `nodeId`: answer to `host`, the visitor's address in `header` (on), or stop (off): the `RemoteProxy`
 *  to send. Each call signs anew, with a new nonce. */
export async function signRemoteProxy(device: Device, nodeId: string, on: boolean, header: string, host: string, now = Date.now()): Promise<agora.v1.IRemoteProxy> {
  const expiresAtMs = now + REMOTE_PROXY_DECISION_MS;
  const nonceBytes = crypto.getRandomValues(new Uint8Array(16));
  const message = remoteProxyMessage(nodeId, device.id, on ? 'proxy-on' : 'proxy-off', header, host, expiresAtMs, toHex(nonceBytes));
  const signature = new Uint8Array(await crypto.subtle.sign({ name: 'ECDSA', hash: 'SHA-256' }, device.keys.privateKey, message as BufferSource));
  return {
    operation: on ? agora.v1.RemoteProxyOp.REMOTE_PROXY_OP_ON : agora.v1.RemoteProxyOp.REMOTE_PROXY_OP_OFF,
    header, host, expiresAtMs, nonce: nonceBytes, signerDeviceId: device.id, signature,
  };
}

// The header names the hub itself reads, as agora_hub::proxy::FORBIDDEN_HEADERS: never a visitor's address.
const FORBIDDEN = ['host', 'origin', 'referer', 'authorization', 'cookie', 'set-cookie', 'content-length', 'content-type', 'transfer-encoding',
  'connection', 'upgrade', 'user-agent', 'sec-websocket-key', 'sec-websocket-protocol'];

/** The header as it is signed (lower case), or undefined when the hub would refuse it (agora_hub::proxy::valid_header). */
export function checkedHeader(name: string): string | undefined {
  const h = name.trim().toLowerCase();
  return h.length > 0 && h.length <= 64 && /^[a-z0-9-]+$/.test(h) && !h.startsWith('-') && !FORBIDDEN.includes(h) ? h : undefined;
}

/** The public name as it is signed (lower case, one final dot removed), or undefined when the hub would refuse it
 *  (agora_hub::proxy::checked_host: labels of 1 to 63 letters, digits and hyphens, at least two, not all digits at the end, no loopback). */
export function checkedHost(name: string): string | undefined {
  const raw = name.trim();
  const n = raw.endsWith('.') ? raw.slice(0, -1) : raw;
  if (n.length === 0 || n.length > 253 || !/^[\x20-\x7e]*$/.test(n)) return undefined;
  const labels = n.split('.');
  const plain = (l: string) => l.length >= 1 && l.length <= 63 && /^[A-Za-z0-9-]+$/.test(l) && !l.startsWith('-') && !l.endsWith('-');
  if (labels.length < 2 || !labels.every(plain) || /^[0-9]+$/.test(labels[labels.length - 1] ?? '')) return undefined;
  const lower = n.toLowerCase();
  return lower === 'localhost' || lower.endsWith('.localhost') ? undefined : lower;
}

/** The locale key of a refusal: the machine's own (`result.refusal`) or an error code of the command. */
export function remoteProxyErrorKey(code: string | undefined, rule?: string): string {
  switch (code) {
    case 'remote.password_required': return 'reach-proxy-err-password';
    case 'remote.proxy_host_invalid': return 'reach-proxy-err-host';
    case 'remote.proxy_header_invalid': return 'reach-proxy-err-header';
    case 'remote.proxy_changed': return 'reach-proxy-err-changed';
    case 'remote.proxy_busy': return 'reach-proxy-err-busy';
    case 'remote.log_unsaved': return 'reach-proxy-err-unsaved';
    case 'node.policy_denied': return rule === 'remote_from_window_off' ? 'reach-access-err-policy' : 'reach-access-err-other';
    case 'auth.forbidden': return 'reach-access-err-limited';
    case 'device.signature_invalid': return 'reach-access-err-signature';
    case 'node.offline': case 'node.timeout': case 'remote.not_hub_machine': case 'protocol.capability_missing': return 'reach-access-err-offline';
    default: return 'reach-access-err-other';
  }
}
