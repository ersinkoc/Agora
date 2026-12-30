// Approvals are answered with a signature from this device's own key (ADR-0020, ADR-0028): ECDSA P-256 over the exact
// message the node rebuilds (crates/agora-node/src/approvals.rs `signed_message`). The private key never leaves the
// browser (non-extractable); the node only accepts it after its owner ran `agora node trust` with the public key.
import { answerLost } from './requestKey';
import { t } from '../i18n';
import { refusalSentence, type Outcome } from './errorText';
import { refusalCode, ROLE_REFUSAL } from './startRefusal';

export function signedMessage(nodeId: string, approvalId: string, approved: boolean): Uint8Array {
  const enc = new TextEncoder();
  const parts = [enc.encode('agora-approval-v1'), enc.encode(nodeId), enc.encode(approvalId)];
  const out: number[] = [];
  parts.forEach((p, i) => {
    if (i > 0) out.push(0);
    out.push(...p);
  });
  out.push(0, approved ? 1 : 0);
  return Uint8Array.from(out);
}

// ADR-0057: a decision on an agent's request to start another is signed over the request exactly as it was shown (a SHA-256 of its
// detail) and the grant that comes with it, so a hub can neither swap the prompt nor add or strip a grant
// (crates/agora-node/src/approvals.rs `start_signed_message`).
export async function startSignedMessage(
  nodeId: string, approvalId: string, approved: boolean, helperGrant: number, helpersMayStart: boolean, detail: string,
  subtle: SubtleCrypto = crypto.subtle,
): Promise<Uint8Array> {
  const enc = new TextEncoder();
  const hash = toHex(new Uint8Array(await subtle.digest('SHA-256', enc.encode(detail) as BufferSource)));
  // ADR-0066: a request that lists settings is decided only over `agora-approval-start-v2`, which names them (length-prefixed) before the
  // hash; one without keeps v1 exactly. The settings are read from the same detail that is shown and hashed.
  // ADR-0059 decision 5: one that lists launch options (a helper that acts without asking) is decided only over
  // `agora-approval-start-v3`, which names the settings and then the option ids (length-prefixed) before the hash.
  const settings = detailSettings(detail);
  const options = detailLaunchOptions(detail).map((o) => o.id);
  const head = [nodeId, approvalId, approved ? '1' : '0', String(helperGrant), helpersMayStart ? '1' : '0'];
  const parts = options.length > 0
    ? ['agora-approval-start-v3', ...head, signedPairs(settings), signedList(options), hash]
    : settings.length > 0
      ? ['agora-approval-start-v2', ...head, signedPairs(settings), hash]
      : ['agora-approval-start-v1', ...head, hash];
  const out: number[] = [];
  parts.forEach((p, i) => {
    if (i > 0) out.push(0);
    out.push(...enc.encode(p));
  });
  return Uint8Array.from(out);
}

/** ADR-0119 decision 12: the scope of a standing grant given on a card for a start another machine asked for. `maxRunning` 0 is no
 * grant (every other field then 0 or false). */
export interface RemoteGrantChoice { maxRunning: number; anyKind: boolean; belowFolder: boolean; chain: boolean; untilMs: number }

export const NO_REMOTE_GRANT: RemoteGrantChoice = Object.freeze({ maxRunning: 0, anyKind: false, belowFolder: false, chain: false, untilMs: 0 });

/** ADR-0119 decision 4: the bytes of a decision on an `agent.start.remote` card: `agora-approval-start-v4`, one NUL, then F(node_id)
 * F(origin_node) F(origin_agent) F(approval_id) F(verdict) F(settings) F(launch_options) F(grant_max_running) F(grant_any_kind)
 * F(grant_below_folder) F(grant_chain) F(grant_until_ms) F(sha256(detail)), F(x) being the UTF-8 byte length of x, `:`, then x; the
 * settings and options written as in v3 (crates/agora-node/src/approvals.rs `start_signed_message_v4`, vectors in
 * schema/fixtures/signing/approval-start-v4.json). The settings and options are read from the detail as shown and hashed. */
export async function remoteStartSignedMessage(
  nodeId: string, originNode: string, originAgent: string, approvalId: string, approved: boolean, grant: RemoteGrantChoice, detail: string,
  subtle: SubtleCrypto = crypto.subtle,
): Promise<Uint8Array> {
  const enc = new TextEncoder();
  const hash = toHex(new Uint8Array(await subtle.digest('SHA-256', enc.encode(detail) as BufferSource)));
  const flag = (b: boolean) => (b ? '1' : '0');
  const fields = [
    nodeId, originNode, originAgent, approvalId, flag(approved),
    signedPairs(detailSettings(detail)), signedList(detailLaunchOptions(detail).map((o) => o.id)),
    String(grant.maxRunning), flag(grant.anyKind), flag(grant.belowFolder), flag(grant.chain), String(grant.untilMs), hash,
  ];
  const body = fields.map((f) => `${enc.encode(f).length}:${f}`).join('');
  return Uint8Array.from([...enc.encode('agora-approval-start-v4'), 0, ...enc.encode(body)]);
}

/** ADR-0119: the signature of a decision on an `agent.start.remote` card. */
export async function signRemoteStart(
  device: Device, nodeId: string, originNode: string, originAgent: string, approvalId: string, approved: boolean, grant: RemoteGrantChoice,
  detail: string, subtle: SubtleCrypto = crypto.subtle,
): Promise<Uint8Array> {
  const message = await remoteStartSignedMessage(nodeId, originNode, originAgent, approvalId, approved, grant, detail, subtle);
  return new Uint8Array(await subtle.sign({ name: 'ECDSA', hash: 'SHA-256' }, device.keys.privateKey, message as BufferSource));
}

/** ADR-0101: the bytes of an "always" answer (`ApprovalResolve.scope` = ALWAYS, approved): `agora-approval-always-v1`, one NUL, then
 * F(node_id) F(approval_id) F(verdict) F(agent_id) F(sha256(action)) F(sha256(detail)) F(always_label) F(always_option_id), where F(x) is
 * the UTF-8 byte length of x, `:`, then x (crates/agora-node/src/approvals.rs, vectors in schema/fixtures/signing/approval-always-v1.json).
 * `agentId` is the node's own id of the agent (no `<node>/` prefix); every text is used exactly as the machine announced it. */
export async function alwaysSignedMessage(
  nodeId: string, approvalId: string, agentId: string, action: string, detail: string, alwaysLabel: string, alwaysOptionId: string,
  subtle: SubtleCrypto = crypto.subtle,
): Promise<Uint8Array> {
  const enc = new TextEncoder();
  const sha = async (x: string) => toHex(new Uint8Array(await subtle.digest('SHA-256', enc.encode(x) as BufferSource)));
  const fields = [nodeId, approvalId, '1', agentId, await sha(action), await sha(detail), alwaysLabel, alwaysOptionId];
  const body = fields.map((f) => `${enc.encode(f).length}:${f}`).join('');
  return Uint8Array.from([...enc.encode('agora-approval-always-v1'), 0, ...enc.encode(body)]);
}

/** ADR-0066: `[id, value]` pairs as signed: the count, then `:<id byte length>:<id>:<value byte length>:<value>` per pair in the order given (UTF-8
 * lengths), so a list can be neither added to, changed nor reordered without changing the bytes. */
export function signedPairs(items: readonly (readonly [string, string])[]): string {
  const n = (x: string) => new TextEncoder().encode(x).length;
  return String(items.length) + items.map(([id, value]) => `:${n(id)}:${id}:${n(value)}:${value}`).join('');
}

/** ADR-0059: ids as signed: the count, then `:<byte length>:<id>` per id in the order given (UTF-8 lengths). */
export function signedList(items: readonly string[]): string {
  const n = (x: string) => new TextEncoder().encode(x).length;
  return String(items.length) + items.map((id) => `:${n(id)}:${id}`).join('');
}

export interface StartOption { id: string; label: string; skipsPermissions: boolean }

/** ADR-0059 decision 5: the launch options a start request's detail lists, read as the node reads them (a `launch_options` list of
 * `{id, label, skips_permissions}`). Whether one skips permissions is the node's word, bound by the signed hash of the detail. */
export function detailLaunchOptions(detail: string): StartOption[] {
  try {
    const d = JSON.parse(detail) as { launch_options?: unknown };
    if (!Array.isArray(d.launch_options)) return [];
    return d.launch_options.map((x) => {
      const o = (typeof x === 'object' && x !== null ? x : {}) as Record<string, unknown>;
      return {
        id: typeof o.id === 'string' ? o.id : '',
        label: typeof o.label === 'string' ? o.label : '',
        skipsPermissions: o.skips_permissions === true,
      };
    });
  } catch {
    return [];
  }
}

/** ADR-0066: the settings a start request's detail lists, read as the node reads them (a `settings` list of `{id, value}`). */
export function detailSettings(detail: string): [string, string][] {
  try {
    const d = JSON.parse(detail) as { settings?: unknown };
    if (!Array.isArray(d.settings)) return [];
    return d.settings.map((x) => {
      const o = (typeof x === 'object' && x !== null ? x : {}) as Record<string, unknown>;
      return [typeof o.id === 'string' ? o.id : '', typeof o.value === 'string' ? o.value : ''] as [string, string];
    });
  } catch {
    return [];
  }
}

/** Why an answer to an approval did not go through, as one of the web's own texts. `auth.forbidden` (this device may not answer for
 * that project) and `ROLE_REFUSAL` (this person's role may not, #1044) are lasting, so they never say to try again. */
/** ADR-0119: the notice for a refused answer to a start another machine asked for. `timed`: it carried a standing grant with a time,
 *  which ends on this window's clock; the machine refuses one whose end is already past on its own clock as it refuses a bad signature,
 *  so that refusal is explained as the likely clock difference. */
export function remoteStartFailureKey(code: string | undefined, timed: boolean): string {
  return timed && code === 'approval.signature_invalid' ? 'start-approval-remote-clock' : approvalFailureKey(code);
}

/** An answer a machine refused because it does not trust this browser. `behind` (F518663): the machine's list, as this window had it at
 *  the refusal, still named this browser (it was removed a moment before), so that list says nothing against the refusal. */
export interface UntrustedAnswer { node: string; behind: boolean }
type TrustLists = ReadonlyMap<string, readonly string[]> | undefined;
export const untrustedAnswer = (node: string, device: string, trusted: TrustLists): UntrustedAnswer => ({ node, behind: !!trusted?.get(node)?.includes(device) });

/** The refused answers that still need their explanation: one is over once the machine's list names this browser again, after a list that
 *  did not. Dropping it on the list from before the refusal left an Allow that seemed to do nothing. The same map when nothing changed. */
export function stillUntrusted(m: ReadonlyMap<string, UntrustedAnswer>, device: string, trusted: TrustLists): ReadonlyMap<string, UntrustedAnswer> {
  let changed = false;
  const next = new Map(m);
  for (const [id, u] of m) {
    const list = trusted?.get(u.node);
    if (!list || list.includes(device) === u.behind) continue;
    changed = true;
    if (u.behind) next.set(id, { ...u, behind: false }); else next.delete(id);
  }
  return changed ? next : m;
}

/** True when an approval refusal means this browser is not trusted by the node yet (not a remote clock mismatch). */
export const isUntrustedRefusal = (code: string | undefined, timed = false): boolean =>
  !timed && code === 'approval.signature_invalid';

export function approvalFailureKey(code: string | undefined): string {
  switch (code) {
    case 'approval.signature_invalid': return 'approval-not-trusted';
    case 'auth.forbidden': return 'approval-forbidden';
    case ROLE_REFUSAL: return 'approval-role';
    // ADR-0090 Amendment A: the run the request named is gone (the agent ended or restarted), or the request ran out of time.
    case 'agent.not_found': return 'approval-no-longer-valid';
    case 'approval.expired': return 'approval-ran-out';
    // ADR-0101: the machine's policy allows single answers only, the agent does not offer that answer, or its bridge is too old.
    case 'approval.scope_forbidden': return 'approval-scope-forbidden';
    case 'approval.scope_unavailable': return 'approval-scope-unavailable';
    case 'approval.adapter_outdated': return 'approval-adapter-outdated';
    // ADR-0028 Amendment A: the machine requires the answer to name what was read, and it was signed the older way.
    case 'approval.signature_required': return 'approval-signature-required';
    // ADR-0110: the agent did not take the answer in time (it may still be working), or it stopped.
    case 'adapter.no_answer': return 'approval-no-answer';
    case 'adapter.agent_exited': return 'approval-agent-exited';
    default: return 'approval-failed';
  }
}

/** The window's notice about an answer: its key, and for a refused answer what the machine answered (t-11979). */
export interface Notice { key: string; refusal?: unknown;
  /** t-13602: the name of the machine the answer was for, put in front of the machine's own words. */
  machine?: string;
  /** F518533: the request whose answer was lost on the way or timed out at the adapter. The list of open requests is the truth about it, so once the request is gone
   *  from there the notice is over (`noticeOver`). */
  request?: string;
  /** F518660: the machine could not take this answer. Another answer can still be on its way. Only a recorded outcome
   *  tells us how the request ended (`answeredKey`). */
  answered?: { node: string; id: string } }

/** The machine had no matching request available to answer at that instant. */
const isGone = (error: unknown): boolean => {
  const e = error as { code?: string; params?: Record<string, string> } | undefined;
  return e?.code === 'protocol.invalid_message' && e.params?.field === 'approval_id';
};

/** F518660: the words for an answer that came too late, by what became of the request: whoever lost the race must not think that their
 *  answer counted. */
export const answeredKey = (notice: Notice, resolved: ReadonlyMap<string, ReadonlyMap<string, 'allowed' | 'denied' | 'ended'>> | undefined): string => {
  const how = notice.answered && resolved?.get(notice.answered.node)?.get(notice.answered.id);
  if (how === undefined) return 'approval-not-taken';
  return how === 'allowed' ? 'approval-answered-allowed' : how === 'denied' ? 'approval-answered-denied' : 'approval-answered';
};

/** The notice for a refused answer (`ApprovalResolve`): `timed` as for `remoteStartFailureKey`. */
export function approvalNotice(error: unknown, timed: boolean, request?: string, machine?: string): Notice {
  if (request !== undefined && answerLost(error as { code?: string; unanswered?: boolean })) return { key: 'approval-unanswered', request };
  if (request !== undefined && isGone(error)) {
    const slash = request.indexOf('/');
    return { key: 'approval-not-taken', answered: { node: request.slice(0, slash), id: request.slice(slash + 1) } };
  }
  const key = remoteStartFailureKey(refusalCode(error, 'ApprovalResolve'), timed);
  const notice: Notice = { key, refusal: error, ...(machine ? { machine } : {}) };
  // Only the adapter timeout says the request is still open. Retire that advice with the card.
  if (key === 'approval-no-answer' && request !== undefined) notice.request = request;
  return notice;
}

/** Whether what `notice` says is over: a notice tied to an open request ends when that request leaves the list. */
export const noticeOver = (notice: Notice | undefined, open: readonly { id: string }[]): boolean =>
  notice?.request !== undefined && !open.some((a) => a.id === notice.request);

/** t-13602: an answer's outcome when the refusal has no words of its own here. An answer that may have arrived says to look before
 *  answering again (the request stays listed while it is open). */
export const APPROVAL_OUTCOME: Outcome = { general: 'approval-failed', notDone: 'approval-not-taken', uncertain: 'approval-uncertain' };
/** A notice in words: its key's, or for a refusal with no words of its own here what happened and what follows (`refusalSentence`: a
 *  machine that cannot read a trust file names itself and the file). */
export const noticeWords = (n: Notice): string => (n.key === APPROVAL_OUTCOME.general ? refusalSentence(n.refusal, APPROVAL_OUTCOME, n.machine) : t(n.key));

export function toHex(bytes: Uint8Array): string {
  return Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join('');
}

export interface Device {
  id: string;
  keys: CryptoKeyPair;
  publicKeyHex: string; // 65-byte uncompressed SEC1 point, the form `agora node trust` takes
}

// Where the key pair lives between visits. IndexedDB can hold CryptoKey objects without exposing the private bytes.
export interface KeyStore {
  load(): Promise<{ id: string; keys: CryptoKeyPair } | undefined>;
  save(d: { id: string; keys: CryptoKeyPair }): Promise<void>;
}

const ALGORITHM = { name: 'ECDSA', namedCurve: 'P-256' } as const;

const inFlight = new WeakMap<KeyStore, Promise<Device>>();
const deviceGen = new WeakMap<KeyStore, number>();

export async function thisDevice(store: KeyStore, subtle: SubtleCrypto = crypto.subtle): Promise<Device> {
  const existing = inFlight.get(store);
  if (existing) return existing;
  const gen = deviceGen.get(store) ?? 0;
  const p = (async (): Promise<Device> => {
    let saved = await store.load();
    if (!saved) {
      const keys = await subtle.generateKey(ALGORITHM, false, ['sign', 'verify']);
      // 64 random bits (ids made before ADR-0061's review have 24 and stay valid: they are read back as stored).
      const suffix = toHex(crypto.getRandomValues(new Uint8Array(8)));
      saved = { id: `web-${suffix}`, keys };
      // t-12214: a `newDevice` that ran while this one waited made this browser's device: take it, never save a second key over it.
      // The check and the save start in one tick; a `newDevice` that starts after this save began is saved after it and wins, as
      // before. Two `newDevice` calls at once both save: the last one stays, and the first caller holds a key that is not stored.
      if ((deviceGen.get(store) ?? 0) !== gen) {
        const current = await store.load();
        if (current) {
          const raw = new Uint8Array(await subtle.exportKey('raw', current.keys.publicKey));
          return { id: current.id, keys: current.keys, publicKeyHex: toHex(raw) };
        }
      }
      await store.save(saved);
    }
    const raw = new Uint8Array(await subtle.exportKey('raw', saved.keys.publicKey));
    return { id: saved.id, keys: saved.keys, publicKeyHex: toHex(raw) };
  })().finally(() => { if (inFlight.get(store) === p) inFlight.delete(store); });
  inFlight.set(store, p);
  return p;
}

/** A new key and device id for this browser, saved in place of the old one: for a browser whose device the owner removed (a removed id
 *  is never registered again, audit F493). The new device is a new browser to the hub and the machines: it waits for approval. */
export async function newDevice(store: KeyStore, subtle: SubtleCrypto = crypto.subtle): Promise<Device> {
  const gen = (deviceGen.get(store) ?? 0) + 1;
  deviceGen.set(store, gen);
  inFlight.delete(store);
  const p = (async (): Promise<Device> => {
    const keys = await subtle.generateKey(ALGORITHM, false, ['sign', 'verify']);
    const saved = { id: `web-${toHex(crypto.getRandomValues(new Uint8Array(8)))}`, keys };
    await store.save(saved);
    const raw = new Uint8Array(await subtle.exportKey('raw', keys.publicKey));
    return { id: saved.id, keys, publicKeyHex: toHex(raw) };
  })().finally(() => { if (inFlight.get(store) === p) inFlight.delete(store); });
  inFlight.set(store, p);
  return p;
}

// WebCrypto returns the 64-byte r||s form the node verifies.
// The signature of a single decision. ADR-0028 Amendment A: when the machine said `signedDetail`, over `agora-approval-v2` (the action
// and the detail exactly as shown); otherwise over `agora-approval-v1`, as every machine before it takes.
export async function signApproval(
  device: Device,
  nodeId: string,
  approvalId: string,
  approved: boolean,
  shown?: { action: string; detail: string },
  subtle: SubtleCrypto = crypto.subtle,
): Promise<Uint8Array> {
  const message = shown
    ? await signedMessageV2(nodeId, approvalId, approved, shown.action, shown.detail, subtle)
    : signedMessage(nodeId, approvalId, approved);
  const sig = await subtle.sign({ name: 'ECDSA', hash: 'SHA-256' }, device.keys.privateKey, message as BufferSource);
  return new Uint8Array(sig);
}

/** ADR-0028 Amendment A: the bytes of a single decision that names what was read: `agora-approval-v2`, one NUL, then F(node_id)
 * F(approval_id) F(verdict) F(action) F(sha256(detail)), where F(x) is the UTF-8 byte length of x, `:`, then x, the verdict `1` or `0`
 * and the hash in lowercase hex (crates/agora-node/src/approvals.rs `signed_message_v2`, vectors in
 * schema/fixtures/signing/approval-v2.json). The action and the detail are used exactly as the machine announced them. */
export async function signedMessageV2(
  nodeId: string, approvalId: string, approved: boolean, action: string, detail: string,
  subtle: SubtleCrypto = crypto.subtle,
): Promise<Uint8Array> {
  const enc = new TextEncoder();
  const hash = toHex(new Uint8Array(await subtle.digest('SHA-256', enc.encode(detail) as BufferSource)));
  const body = [nodeId, approvalId, approved ? '1' : '0', action, hash].map((f) => `${enc.encode(f).length}:${f}`).join('');
  return Uint8Array.from([...enc.encode('agora-approval-v2'), 0, ...enc.encode(body)]);
}

// The signature of a decision on a start request (ADR-0057).
export async function signStart(
  device: Device, nodeId: string, approvalId: string, approved: boolean, helperGrant: number, helpersMayStart: boolean, detail: string,
  subtle: SubtleCrypto = crypto.subtle,
): Promise<Uint8Array> {
  const message = await startSignedMessage(nodeId, approvalId, approved, helperGrant, helpersMayStart, detail, subtle);
  return new Uint8Array(await subtle.sign({ name: 'ECDSA', hash: 'SHA-256' }, device.keys.privateKey, message as BufferSource));
}

/** ADR-0101: the signature of an "always" answer (only ever an Allow). */
export async function signAlways(
  device: Device, nodeId: string, approvalId: string, agentId: string, action: string, detail: string, alwaysLabel: string, alwaysOptionId: string,
  subtle: SubtleCrypto = crypto.subtle,
): Promise<Uint8Array> {
  const message = await alwaysSignedMessage(nodeId, approvalId, agentId, action, detail, alwaysLabel, alwaysOptionId, subtle);
  return new Uint8Array(await subtle.sign({ name: 'ECDSA', hash: 'SHA-256' }, device.keys.privateKey, message as BufferSource));
}

export function indexedDbStore(): KeyStore | undefined {
  if (typeof indexedDB === 'undefined') return undefined;
  const open = () =>
    new Promise<IDBDatabase>((resolve, reject) => {
      const r = indexedDB.open('agora-device', 1);
      r.onupgradeneeded = () => r.result.createObjectStore('keys');
      r.onsuccess = () => resolve(r.result);
      r.onerror = () => reject(r.error);
    });
  const run = <T,>(mode: IDBTransactionMode, f: (s: IDBObjectStore) => IDBRequest<T>) =>
    open().then(
      (db) =>
        new Promise<T>((resolve, reject) => {
          const req = f(db.transaction('keys', mode).objectStore('keys'));
          req.onsuccess = () => {
            // WebKit can throw DataCloneError while reading a successful request's result.
            // Reject the pending operation. An unreadable device must never count as a missing one.
            try { resolve(req.result); } catch (error) { reject(error); }
          };
          req.onerror = () => reject(req.error);
        }).finally(() => db.close()),
    );
  return {
    load: () => run('readonly', (s) => s.get('device')) as Promise<{ id: string; keys: CryptoKeyPair } | undefined>,
    save: async (d) => { await run('readwrite', (s) => s.put(d, 'device')); },
  };
}
