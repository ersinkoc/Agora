// ADR-0019 Amendment A (t-645): updating a machine from the window. The window offers a machine the newest release of the channel it
// follows that is newer than what it runs and not newer than the hub's own (decision 9), signs the person's decision
// (`agora-node-update-v1`, the same bytes as `agora_protocol::node_update::signed_message`, vectors in
// schema/fixtures/signing/node-update-v1.json) and sends `NodeUpdate` to that machine. The machine checks everything again itself.
import type { agora } from '../gen/agora';
import { toHex, type Device } from './approval';
import type { MachineModel } from './view';
import type { Outcome } from './errorText';

const enc = new TextEncoder();

/** `F(x)`: the decimal byte length of `x`, `:`, then `x`. */
function field(out: number[], x: string) {
  const bytes = enc.encode(x);
  out.push(...enc.encode(`${bytes.length}:`), ...bytes);
}

/** What a person signs to update `nodeId` (`agora-node-update-v1`). */
export interface UpdateDecision {
  nodeId: string;
  version: string;
  channel: string;
  target: string;
  manifestSha256: string;
  binarySha256: string;
  expiresAtMs: number;
  nonce: string;
}

/** The signed bytes: `agora-node-update-v1`, NUL, then F(node_id) F(version) F(channel) F(target) F(manifest_sha256) F(binary_sha256)
 *  F(expires_at_ms) F(nonce). */
export function nodeUpdateMessage(d: UpdateDecision): Uint8Array {
  const out: number[] = [...enc.encode('agora-node-update-v1'), 0];
  for (const x of [d.nodeId, d.version, d.channel, d.target, d.manifestSha256, d.binarySha256, String(d.expiresAtMs), d.nonce]) field(out, x);
  return new Uint8Array(out);
}

/** A release version: `X.Y.Z` or `X.Y.Z-preview.N`, digits only (as `agora_protocol::release::version_shape`). */
export function versionShape(v: string): boolean {
  return /^\d{1,9}\.\d{1,9}\.\d{1,9}(-preview\.\d{1,9})?$/.test(v);
}

/** The channel of a release version. */
export function channelOf(v: string): 'stable' | 'preview' {
  return v.includes('-preview.') ? 'preview' : 'stable';
}

/** Older first, as the node orders them: by the numbers, a preview before the release it leads to, then by its preview number. */
export function compareVersions(a: string, b: string): number {
  const key = (v: string): number[] => {
    const [core = '', pre] = v.split('-preview.');
    const nums = core.split('.').map((p) => Number(p));
    return [...nums, pre === undefined ? Number.MAX_SAFE_INTEGER : Number(pre)];
  };
  const ka = key(a), kb = key(b);
  for (let i = 0; i < Math.max(ka.length, kb.length); i++) {
    const d = (ka[i] ?? 0) - (kb[i] ?? 0);
    if (d !== 0) return d < 0 ? -1 : 1;
  }
  return 0;
}

/** What the window offers one machine: the release, its target's entry, and the manifest's SHA-256 to sign. */
export interface UpdateOffer {
  version: string;
  channel: string;
  target: string;
  manifestSha256: string;
  binarySha256: string;
  size: number;
}

/** The most a node takes of a release (`agora_protocol::release::MAX_MANIFEST_BYTES`, `MAX_PROGRAM_BYTES`). */
export const MAX_MANIFEST_BYTES = 64 * 1024;
export const MAX_PROGRAM_BYTES = 200 * 1024 * 1024;

const sha256Hex = async (bytes: Uint8Array): Promise<string> =>
  toHex(new Uint8Array(await crypto.subtle.digest('SHA-256', bytes as BufferSource)));

/** The kept release to offer a machine that runs `current` on `target` and follows `channel`: the newest kept release of that channel that is
 *  newer than `current`, not newer than the hub (`hubVersion`), and has a binary for `target` within the sizes a node takes. `undefined` when there is none. */
export function releaseFor(
  releases: readonly agora.v1.IReleaseEntry[],
  current: string,
  target: string,
  channel: string,
  hubVersion: string,
): { version: string; manifest: Uint8Array; sha256: string; size: number } | undefined {
  if (!versionShape(current) || !versionShape(hubVersion) || !target || (channel !== 'stable' && channel !== 'preview')) return undefined;
  const fits = releases
    .filter((r) => typeof r.version === 'string' && versionShape(r.version) && r.channel === channel && channelOf(r.version) === channel)
    .filter((r) => compareVersions(r.version as string, current) > 0 && compareVersions(r.version as string, hubVersion) <= 0)
    .sort((a, b) => compareVersions(b.version as string, a.version as string));
  for (const r of fits) {
    const t = (r.targets ?? []).find((x) => x.target === target);
    const sha = t?.sha256 ?? '';
    const size = Number(t?.size ?? 0);
    if (!t || !/^[0-9a-f]{64}$/.test(sha) || !r.manifest || r.manifest.length === 0) continue;
    if (r.manifest.length > MAX_MANIFEST_BYTES || !(size <= MAX_PROGRAM_BYTES)) continue; // the node refuses these
    return { version: r.version as string, manifest: r.manifest, sha256: sha, size };
  }
  return undefined;
}

/** [`releaseFor`] as an offer a person can sign: with its manifest's hash. */
export async function offerFor(
  releases: readonly agora.v1.IReleaseEntry[],
  current: string,
  target: string,
  channel: string,
  hubVersion: string,
): Promise<UpdateOffer | undefined> {
  const r = releaseFor(releases, current, target, channel, hubVersion);
  return r && { version: r.version, channel, target, manifestSha256: await sha256Hex(r.manifest), binarySha256: r.sha256, size: r.size };
}

/** How long a signed decision stays valid (the machine takes at most 15 minutes). */
export const DECISION_MS = 5 * 60_000;

/** This device's signed decision to update `nodeId` to `offer`: the `NodeUpdate` to send. */
export async function signUpdate(device: Device, nodeId: string, offer: UpdateOffer, now = Date.now()): Promise<agora.v1.INodeUpdate> {
  const decision: UpdateDecision = {
    nodeId,
    version: offer.version,
    channel: offer.channel,
    target: offer.target,
    manifestSha256: offer.manifestSha256,
    binarySha256: offer.binarySha256,
    expiresAtMs: now + DECISION_MS,
    nonce: toHex(crypto.getRandomValues(new Uint8Array(16))),
  };
  const signature = new Uint8Array(
    await crypto.subtle.sign({ name: 'ECDSA', hash: 'SHA-256' }, device.keys.privateKey, nodeUpdateMessage(decision) as BufferSource),
  );
  return {
    version: decision.version,
    channel: decision.channel,
    target: decision.target,
    manifestSha256: decision.manifestSha256,
    binarySha256: decision.binarySha256,
    expiresAtMs: decision.expiresAtMs,
    nonce: decision.nonce,
    signerDeviceId: device.id,
    signature,
  };
}

export const UPDATE_OUTCOME: Outcome = { general: 'machine-update-err-other', notDone: 'machine-update-not-done', uncertain: 'machine-update-uncertain' };

/** The locale key of an update refusal (`update.*` and the few others an update can meet). */
export function updateErrorKey(code: string | undefined): string {
  const known = ['needs_approval', 'not_newer', 'signature', 'manifest', 'busy', 'too_large', 'supervisor_too_old', 'holder_incompatible',
    'failed_before', 'not_available', 'channel'];
  const tail = code?.startsWith('update.') ? code.slice('update.'.length) : '';
  if (known.includes(tail)) return `machine-update-err-${tail.replaceAll('_', '-')}`;
  if (code === 'auth.forbidden') return 'machine-update-err-limited';
  if (code === 'protocol.capability_missing') return 'machine-update-err-capability';
  if (code === 'node.offline' || code === 'node.timeout') return 'machine-update-err-offline';
  return 'machine-update-err-other';
}

/** What the window asks of the hub and a machine to update it (the owner's window; signed by this device in the caller). */
export interface UpdateActions {
  /** The releases the hub keeps (every channel) and the hub's own version. */
  releases: () => Promise<{ releases: agora.v1.IReleaseEntry[]; hubVersion: string }>;
  /** Signs this device's decision for `offer` on `node` and sends it; rejects with the refusal's code. */
  update: (node: string, offer: UpdateOffer) => Promise<void>;
  /** ADR-0019 Amendment C, C3c: only from a hub that offers `hub.restart.v1` to this window. Your Agora downloads and keeps `version`
   *  (rejects with the refusal's code); and restarts into the newer release it keeps, answering the version it restarts into. */
  keep?: (version: string) => Promise<void>;
  restartHub?: () => Promise<string>;
}

/** Whether a machine can be offered an update: online, offering `node.update.v1`, and naming its release target, channel and version. */
export function updatable(m: MachineModel): boolean {
  return m.online && !!m.takesUpdates && !!m.releaseTarget && !!m.updateChannel && !!m.build && versionShape(m.build);
}

/** How long the supervisor waits for a new release to start before it puts the previous one back (`UPDATE_START_WAIT` in
 *  `crates/agora/src/supervise.rs`): change both together. */
export const UPDATE_START_WAIT_MS = 60_000;

/** t-601: how long a Mac may stay out of reach after its update said `restarting` before the window says why that may be: the
 *  supervisor's start wait, then a margin for the new release to reach the hub. */
export const LOCAL_NETWORK_HINT_AFTER_MS = UPDATE_START_WAIT_MS + 30_000;

/** t-601: whether to tell the person that macOS may be keeping a Mac off the local network. A new Agora program on a Mac may need the
 *  Local Network permission again, and until it has it the machine cannot reach a hub on the local network, so it says nothing more. The
 *  window only infers it: a Mac, out of reach, whose last word was `restarting` into a version it has not come back with, for longer than
 *  [`LOCAL_NETWORK_HINT_AFTER_MS`]. A start since then, also with the old version (put back by hand), reached the hub: whatever keeps the
 *  machine away later is not this. Pure: `nowMs` is the window's clock. */
export function localNetworkHint(m: Pick<MachineModel, 'os' | 'online' | 'build' | 'update'>, nowMs: number): boolean {
  const u = m.update;
  return m.os === 'macos' && !m.online && u?.stage === 'restarting' && !u.startedSince && m.build !== u.version
    && nowMs - u.atMs >= LOCAL_NETWORK_HINT_AFTER_MS;
}
