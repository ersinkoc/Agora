import type { agora } from '../gen/agora.js';
import type { Device } from './approval';

type Prepared = agora.v1.GitHubPreparedAction.$Properties;
type Decision = agora.v1.GitHubActionDecision.$Properties;
const utf8 = new TextEncoder();

export function githubActionBytes(action: Prepared, decision: Decision): Uint8Array {
  const input = action.input;
  if (!input || !input.number || !input.kind || !input.operation || !action.nodeId || !action.projectId
    || !action.repositoryId || !action.providerRevision || !(action.actionId instanceof Uint8Array)
    || action.actionId.length !== 16 || !(action.bindingRevision instanceof Uint8Array)
    || action.bindingRevision.length !== 32 || !decision.deviceId || !(decision.nonce instanceof Uint8Array)
    || decision.nonce.length !== 16 || !decision.expiresAtMs) throw new Error();
  const parts: Uint8Array[] = [utf8.encode('agora-github-action-v1\0')];
  const size = (n: number) => {
    const value = new Uint8Array(4);
    new DataView(value.buffer).setUint32(0, n);
    return value;
  };
  const u64 = (n: bigint) => {
    const value = new Uint8Array(8);
    new DataView(value.buffer).setBigUint64(0, n);
    return value;
  };
  const field = (value: Uint8Array) => parts.push(size(value.length), value);
  for (const value of [utf8.encode(action.nodeId), utf8.encode(decision.deviceId), action.actionId, decision.nonce]) field(value);
  parts.push(u64(BigInt(decision.expiresAtMs.toString())));
  field(utf8.encode(action.projectId));
  field(action.bindingRevision);
  parts.push(u64(BigInt(action.repositoryId.toString())), Uint8Array.of(input.kind), size(input.number), Uint8Array.of(input.operation));
  field(utf8.encode(action.providerRevision));
  field(utf8.encode(input.text ?? ''));
  const all = new Uint8Array(parts.reduce((n, value) => n + value.length, 0));
  let offset = 0;
  for (const part of parts) {
    all.set(part, offset);
    offset += part.length;
  }
  return all;
}

export async function signGitHubAction(device: Device, action: Prepared): Promise<Decision> {
  const expiresAtMs = Math.min(Number(action.expiresAtMs?.toString()), Date.now() + 120_000);
  if (!action.canExecute || !(expiresAtMs > Date.now())) throw new Error();
  const decision = { actionId: action.actionId, deviceId: device.id, nonce: crypto.getRandomValues(new Uint8Array(16)), expiresAtMs };
  const message = githubActionBytes(action, decision);
  const signature = new Uint8Array(await crypto.subtle.sign({ name: 'ECDSA', hash: 'SHA-256' }, device.keys.privateKey, message as BufferSource));
  return { ...decision, signature };
}
