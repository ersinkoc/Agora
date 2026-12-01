import type { agora } from '../gen/agora';
import { toHex, type Device } from './approval';
import { num, type MachineModel } from './view';

// ADR-0142: installing an agent program on a machine from the window. The machine plans the install from its own signed list; the window
// shows every field of that plan, checks that the hash it is asked to sign is the hash of exactly those fields, and this device signs it
// (`agent-install-v1`; vectors in schema/fixtures/signing/agent-install-v1.json, shared with the node).

/** The machine installs from its signed list (it offers `agents.install` and the hub publishes it). */
export const canInstallAgents = (m: Pick<MachineModel, 'online' | 'capabilities'>): boolean =>
  m.online && !!m.capabilities?.includes('agents.install');

/** One entry of the machine's list, as it says it stands there. */
export interface Package {
  name: string;
  display: string;
  publisher: string;
  version: string;
  installedVersion: string;
  /** `missing`, `installed`, `outdated`, `newer`, `broken`, `not-offered`, or `unknown`. */
  state: string;
  /** A program of that name was found outside Agora's folder (it is left alone). */
  yours: boolean;
  changelog: string;
  /** Versions kept on the machine from earlier installs that it may go back to, newest first (ADR-0142 Amendment A). */
  kept: string[];
}

const STATES: Record<number, string> = { 1: 'missing', 2: 'installed', 3: 'outdated', 4: 'newer', 5: 'broken', 6: 'not-offered' };

export function packagesOf(r: agora.v1.IAgentPackageListResult | null | undefined): Package[] {
  return (r?.packages ?? []).map((p) => ({
    name: p.name ?? '',
    display: p.display ?? '',
    publisher: p.publisher ?? '',
    version: p.version ?? '',
    installedVersion: p.installedVersion ?? '',
    state: STATES[Number(p.state ?? 0)] ?? 'unknown',
    yours: !!p.installedByYou,
    changelog: (p.changelog ?? '').startsWith('https://') ? p.changelog ?? '' : '',
    kept: (p.keptVersions ?? []).filter((v) => typeof v === 'string' && v !== ''),
  }));
}

/** Installing (or updating) is offered for these. */
export const installable = (p: Package): boolean => p.state === 'missing' || p.state === 'outdated';

/** The machine's plan, field by field, in the order the signed bytes take them. */
export interface InstallAction {
  nodeId: string;
  name: string;
  display: string;
  version: string;
  installedVersion: string;
  change: number;
  installer: string;
  platform: string;
  url: string;
  sha256: string;
  archivePath: string;
  publisher: string;
  publisherKey: string;
  signatureKey: string;
  targetDir: string;
  launcher: string;
  listVersion: number;
  verifyArgs: string[];
}

export interface InstallPlan { action: InstallAction; hash: Uint8Array }

export function planOf(r: agora.v1.IAgentInstallPlanResult | null | undefined): InstallPlan | undefined {
  const a = r?.action;
  if (!a) return undefined;
  return {
    action: {
      nodeId: a.nodeId ?? '',
      name: a.name ?? '',
      display: a.display ?? '',
      version: a.version ?? '',
      installedVersion: a.installedVersion ?? '',
      change: Number(a.change ?? 0),
      installer: a.installer ?? '',
      platform: a.platform ?? '',
      url: a.url ?? '',
      sha256: a.sha256 ?? '',
      archivePath: a.archivePath ?? '',
      publisher: a.publisher ?? '',
      publisherKey: a.publisherKey ?? '',
      signatureKey: a.signatureKey ?? '',
      targetDir: a.targetDir ?? '',
      launcher: a.launcher ?? '',
      listVersion: num(a.listVersion),
      verifyArgs: [...(a.verifyArgs ?? [])],
    },
    hash: r?.actionHash ? new Uint8Array(r.actionHash) : new Uint8Array(),
  };
}

const enc = new TextEncoder();
/** `F(x)`: the decimal byte length of `x`, `:`, then `x`. */
function field(out: number[], x: string | Uint8Array) {
  const bytes = typeof x === 'string' ? enc.encode(x) : x;
  out.push(...enc.encode(`${bytes.length}:`), ...bytes);
}

/** `agent-install-action-v1`: every field of the action in field-number order (ADR-0142 item 5). */
export function actionBytes(a: InstallAction): Uint8Array {
  const out: number[] = [...enc.encode('agent-install-action-v1'), 0];
  for (const x of [a.nodeId, a.name, a.display, a.version, a.installedVersion, String(a.change), a.installer, a.platform, a.url, a.sha256,
    a.archivePath, a.publisher, a.publisherKey, a.signatureKey, a.targetDir, a.launcher, String(a.listVersion), String(a.verifyArgs.length)]) {
    field(out, x);
  }
  for (const arg of a.verifyArgs) field(out, arg);
  return new Uint8Array(out);
}

/** `agent-install-v1`: what this device signs. */
export function installMessage(node: string, name: string, version: string, hash: Uint8Array, nonce: string, expires: number): Uint8Array {
  const out: number[] = [...enc.encode('agent-install-v1'), 0];
  for (const x of [node, name, version, toHex(hash), nonce, String(expires)]) field(out, x);
  return new Uint8Array(out);
}

/** Whether `plan.hash` is the SHA-256 of exactly the fields shown, for `node`. A window never signs a hash it did not compute itself. */
export async function planHolds(node: string, plan: InstallPlan): Promise<boolean> {
  if (plan.action.nodeId !== node || plan.hash.length !== 32) return false;
  const own = new Uint8Array(await crypto.subtle.digest('SHA-256', actionBytes(plan.action) as BufferSource));
  return own.every((b, i) => b === plan.hash[i]);
}

/** This device's signed word on `plan` (valid for two minutes; the node accepts at most ten). */
export async function signInstall(device: Device, node: string, plan: InstallPlan, version: string) {
  const nonce = toHex(crypto.getRandomValues(new Uint8Array(16)));
  const expiresAtMs = Date.now() + 120_000;
  const message = installMessage(node, plan.action.name, version, plan.hash, nonce, expiresAtMs);
  const signature = new Uint8Array(await crypto.subtle.sign({ name: 'ECDSA', hash: 'SHA-256' }, device.keys.privateKey, message as BufferSource));
  return { deviceId: device.id, nonce, expiresAtMs, signature };
}

/** The host a download comes from, as the card says it ("from where"). */
export function sourceHost(url: string): string {
  try { return new URL(url).host; } catch { return ''; }
}

/** How an install ended, as the machine recorded it (`AgentInstallFinished`). */
export interface InstallFinished { node: string; installId: string; name: string; version: string; previous: string; code: string; detail: string }

/** The locale key of an install refusal or failure (`agent.install.*` and the few others an install can meet). */
export function installErrorKey(code: string | undefined): string {
  const known = ['index_invalid', 'not_approved', 'approval_mismatch', 'download_failed', 'checksum_mismatch', 'signature_invalid', 'needs_admin',
    'disk_full', 'verify_failed', 'timeout', 'unsupported_platform', 'unsupported_format', 'not_offered', 'in_progress', 'revoked', 'downgrade'];
  const tail = code?.startsWith('agent.install.') ? code.slice('agent.install.'.length) : '';
  if (known.includes(tail)) return `install-err-${tail.replaceAll('_', '-')}`;
  if (code === 'node.policy_denied') return 'install-err-off';
  if (code === 'auth.forbidden') return 'install-err-limited';
  if (code === 'protocol.capability_missing') return 'install-err-capability';
  return 'install-err-other';
}
