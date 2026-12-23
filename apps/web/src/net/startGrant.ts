// ADR-0170 (t-5861 step 4): the owner's permission for agents to start agents on one machine, for one project, as the window builds and
// signs it. The bytes are the machine's own (`agora_protocol::start_grant`, vectors in schema/fixtures/signing/start-grant-v1.json): the
// domain `agora-start-grant-v1`, a NUL byte, then each field as F(x) (its UTF-8 byte length in decimal, `:`, x), the folders framed one by
// one inside their field. The machine checks the signature against its own owner devices before it keeps the permission, and again before
// every start it covers. Pure but for the signature and the id.
import { useEffect, useRef, useState, useSyncExternalStore } from 'react';
import type { agora } from '../gen/agora.js';
import type { Device } from './approval';
import type { CommandBody } from './live';
import { freshNonce } from './quotaShare';
import { answerLost } from './requestKey';
import { uint64 } from './teamActions';

const enc = new TextEncoder();
const DOMAIN = [...enc.encode('agora-start-grant-v1'), 0];
const field = (b: Uint8Array | string): number[] => {
  const bytes = typeof b === 'string' ? enc.encode(b) : b;
  return [...enc.encode(`${bytes.length}:`), ...bytes];
};

/** The capability of a machine that keeps the owner's permission and starts agents' agents under it. */
export const START_GRANT_CAPABILITY = 'agent.start_grant.v1';
/** Who the permission lets start agents, in the order the signed bytes list them: every agent of the project, its bound leader. */
export const WHO = ['any', 'leader'] as const;
export type Who = (typeof WHO)[number];
/** The defaults of ADR-0170 and the widest each may be signed (`agora_protocol::start_grant`). */
export const DEFAULT_DAYS = 7;
export const MAX_DAYS = 30;
export const DEFAULT_MAX_RUNNING = 6;
export const MAX_RUNNING_CAP = 64;
export const DEFAULT_STARTS_PER_HOUR = 20;
export const STARTS_PER_HOUR_CAP = 360;
export const DEFAULT_QUOTA_PERCENT = 80;
const MAX_KINDS = 64;
const MAX_FOLDERS = 32;
const DAY_MS = 86_400_000;

export interface StartGrantFields {
  nodeId: string;
  projectId: string;
  grantId: string;
  who: readonly string[];
  kinds: readonly string[];
  folders: readonly string[];
  skipPermissions: boolean;
  maxRunning: number;
  startsPerHour: number;
  quotaPercent: number;
  issuedAtMs: number;
  expiresAtMs: number;
  signerDeviceId: string;
}

/** The signed bytes of a permission, the lists in the order it carries them (see [`sortedUnique`]). */
export function startGrantMessage(g: StartGrantFields): Uint8Array {
  const folders = g.folders.flatMap((f) => field(f));
  const parts: (string | Uint8Array)[] = [
    g.nodeId, g.projectId, g.grantId, g.who.join(','), g.kinds.join(','), Uint8Array.from(folders), g.skipPermissions ? '1' : '0',
    String(g.maxRunning), String(g.startsPerHour), String(g.quotaPercent), BigInt(g.issuedAtMs).toString(),
    BigInt(g.expiresAtMs).toString(), g.signerDeviceId,
  ];
  return Uint8Array.from([...DOMAIN, ...parts.flatMap(field)]);
}

/** Sorted by their UTF-8 bytes, without repeats: the machine refuses any other order. */
export function sortedUnique(items: readonly string[]): string[] {
  const bytes = (s: string) => enc.encode(s);
  const cmp = (a: string, b: string) => {
    const x = bytes(a);
    const y = bytes(b);
    for (let i = 0; i < Math.min(x.length, y.length); i++) if (x[i] !== y[i]) return (x[i] as number) - (y[i] as number);
    return x.length - y.length;
  };
  return [...new Set(items)].sort(cmp);
}

/** A kind id as manifests name kinds: 1 to 64 of `a-z 0-9 . _ -`, starting with a letter or digit. */
const kindOk = (k: string) => /^[a-z0-9][a-z0-9._-]{0,63}$/.test(k);
/** A folder: not empty, at most 4096 bytes, no control character. */
// eslint-disable-next-line no-control-regex
const folderOk = (f: string) => f.length > 0 && enc.encode(f).length <= 4096 && !/[\u0000-\u001f\u007f-\u009f]/.test(f);
const within = (n: number, low: number, high: number) => Number.isInteger(n) && n >= low && n <= high;

export interface StartGrantRequest {
  nodeId: string;
  /** The project as that machine keeps it. */
  projectId: string;
  who: readonly Who[];
  kinds: readonly string[];
  folders: readonly string[];
  skipPermissions: boolean;
  maxRunning: number;
  startsPerHour: number;
  quotaPercent: number;
  days: number;
}

/** Why a request cannot be signed as it stands (`undefined`: it can). The words are the dialog's. */
export type StartGrantProblem = 'who' | 'kinds' | 'folders' | 'limits' | 'days';

export function problemOf(r: StartGrantRequest): StartGrantProblem | undefined {
  if (r.who.length === 0 || !r.who.every((w) => (WHO as readonly string[]).includes(w))) return 'who';
  if (r.kinds.length === 0 || r.kinds.length > MAX_KINDS || !r.kinds.every(kindOk)) return 'kinds';
  if (r.folders.length === 0 || r.folders.length > MAX_FOLDERS || !r.folders.every(folderOk)) return 'folders';
  if (!within(r.maxRunning, 1, MAX_RUNNING_CAP) || !within(r.startsPerHour, 1, STARTS_PER_HOUR_CAP) || !within(r.quotaPercent, 1, 100)) {
    return 'limits';
  }
  if (!within(r.days, 1, MAX_DAYS)) return 'days';
  return undefined;
}

/**
 * A `StartGrantSet` for the machine, signed by this device: `undefined` when the request is not one the machine would take
 * ([`problemOf`]). The permission replaces the one in force there for the project.
 */
export async function signStartGrant(device: Device, r: StartGrantRequest, nowMs = Date.now(), grantId = freshNonce(),
  subtle: SubtleCrypto = crypto.subtle): Promise<agora.v1.StartGrantSet.$Properties | undefined> {
  if (problemOf(r)) return undefined;
  const fields: StartGrantFields = {
    nodeId: r.nodeId, projectId: r.projectId, grantId, who: sortedUnique(r.who), kinds: sortedUnique(r.kinds),
    folders: sortedUnique(r.folders), skipPermissions: r.skipPermissions, maxRunning: r.maxRunning, startsPerHour: r.startsPerHour,
    quotaPercent: r.quotaPercent, issuedAtMs: nowMs, expiresAtMs: nowMs + r.days * DAY_MS, signerDeviceId: device.id,
  };
  const signature = new Uint8Array(await subtle.sign({ name: 'ECDSA', hash: 'SHA-256' }, device.keys.privateKey,
    startGrantMessage(fields) as BufferSource));
  return {
    grant: {
      nodeId: fields.nodeId, projectId: fields.projectId, grantId, who: [...fields.who], kinds: [...fields.kinds], folders: [...fields.folders],
      skipPermissions: fields.skipPermissions, maxRunning: fields.maxRunning, startsPerHour: fields.startsPerHour,
      quotaPercent: fields.quotaPercent, issuedAtMs: uint64(String(nowMs)), expiresAtMs: uint64(String(fields.expiresAtMs)),
      signerDeviceId: device.id, signature,
    },
  };
}

/** A permission in force on a machine, as the owner's window shows it. */
export interface StartGrantInForce {
  projectId: string;
  grantId: string;
  who: string[];
  kinds: string[];
  folders: string[];
  skipPermissions: boolean;
  maxRunning: number;
  startsPerHour: number;
  quotaPercent: number;
  expiresAtMs: number;
  /** Agents it started that run now (and theirs), and its starts in the last hour. */
  running: number;
  startsThisHour: number;
}

/** The machine's permissions from its `GrantList` answer, the ended ones left out. */
export function inForce(list: readonly agora.v1.IStartGrantInfo[] | null | undefined, nowMs: number): StartGrantInForce[] {
  const out: StartGrantInForce[] = [];
  for (const i of list ?? []) {
    const g = i.grant;
    if (!g) continue;
    const expiresAtMs = Number(g.expiresAtMs ?? 0);
    if (expiresAtMs <= nowMs) continue;
    out.push({
      projectId: g.projectId ?? '', grantId: g.grantId ?? '', who: [...(g.who ?? [])], kinds: [...(g.kinds ?? [])],
      folders: [...(g.folders ?? [])], skipPermissions: !!g.skipPermissions, maxRunning: g.maxRunning ?? 0,
      startsPerHour: g.startsPerHour ?? 0, quotaPercent: g.quotaPercent ?? 0, expiresAtMs, running: i.running ?? 0,
      startsThisHour: i.startsThisHour ?? 0,
    });
  }
  return out.sort((a, b) => a.projectId.localeCompare(b.projectId));
}

/** Whether the owner's window offers the permission for a machine: it keeps permissions (its capability) and is online. */
export const startGrantOffered = (m: { online: boolean; capabilities?: readonly string[] }): boolean =>
  m.online && !!m.capabilities?.includes(START_GRANT_CAPABILITY);

/** The window's own words for a refusal a person can act on, by its code (`undefined`: the shared error words). */
export function startGrantFailureKey(code: string | undefined): string | undefined {
  switch (code) {
    case 'approval.signature_invalid': return 'start-grant-failed-signature';
    case 'agent.start_not_granted': return 'start-grant-failed-ended';
    case 'protocol.capability_missing': return 'start-grant-failed-unsupported';
    case 'auth.forbidden': return 'start-grant-failed-forbidden';
    default: return undefined;
  }
}

/** An installed kind of the machine, as the dialog lists it. */
export interface InstalledKind { kind: string; name: string }

interface StartGrantProject {
  projectId: string;
  name: string;
  path: string;
  /** A known checkout makes this machine eligible for the hub's statement of the requesting project. */
  checkout?: boolean;
}

/** Why a change did not happen: a refusal's code, or the code with its parameters as the machine sent them (t-11993: a machine that
 *  cannot read a trust file names itself and the file).
 *  `unanswered` (F519016): the change was sent and no answer came (the link ended, or the machine did not answer the hub in time), so it
 *  may have been done. */
export type StartGrantFailure = string | { code: string; params?: Record<string, unknown>; unanswered?: true };

/** What the owner's window can do on a machine; each change resolves to `undefined` when the machine took it, else its refusal
 *  (`StartGrantFailure`). */
export interface StartGrantAccess {
  /** The projects checked out on the machine (its folder there), as the window knows them now. */
  projects(nodeId: string): StartGrantProject[];
  list(nodeId: string): Promise<StartGrantInForce[]>;
  kinds(nodeId: string): Promise<InstalledKind[]>;
  set(r: StartGrantRequest): Promise<StartGrantFailure | undefined>;
  end(nodeId: string, projectId: string): Promise<StartGrantFailure | undefined>;
  stopStarted(nodeId: string, projectId: string): Promise<StartGrantFailure | undefined>;
}

type Command = (node: string, body: CommandBody) => Promise<agora.v1.CommandOk.$Properties>;
const failureOf = (e: unknown): StartGrantFailure => {
  const { code, params, unanswered } = (e ?? {}) as { code?: unknown; params?: unknown; unanswered?: unknown };
  if (answerLost({ code: typeof code === 'string' ? code : undefined, unanswered: unanswered === true })) return { code: String(code), unanswered: true };
  if (typeof code !== 'string') return 'hub.unreachable';
  return typeof params === 'object' && params !== null ? { code, params: params as Record<string, unknown> } : code;
};

/** Sign with `device`, send to the machine: the one way the window changes a permission. */
export function startGrantAccess(command: Command, device: Device,
  projects: (nodeId: string) => StartGrantProject[]): StartGrantAccess {
  const run = async (nodeId: string, body: CommandBody): Promise<StartGrantFailure | undefined> => {
    try {
      await command(nodeId, body);
      return undefined;
    } catch (e) {
      return failureOf(e);
    }
  };
  return {
    projects,
    async list(nodeId) {
      const ok = await command(nodeId, { grantList: {} });
      return inForce(ok.grantList?.startGrants, Date.now());
    },
    async kinds(nodeId) {
      const ok = await command(nodeId, { agentKinds: {} });
      return (ok.agentKinds?.kinds ?? []).filter((k) => k.installed && k.kind).map((k) => ({ kind: k.kind ?? '', name: k.displayName || k.kind || '' }));
    },
    async set(r) {
      const set = await signStartGrant(device, r);
      return set ? run(r.nodeId, { startGrantSet: set }) : 'protocol.invalid_message';
    },
    end: (nodeId, projectId) => run(nodeId, { startGrantEnd: { projectId } }),
    stopStarted: (nodeId, projectId) => run(nodeId, { startedAgentsStop: { projectId } }),
  };
}

// The window's one access, registered by the app for the owner of the whole Agora with this device's key; absent otherwise.
let current: StartGrantAccess | undefined;
const listeners = new Set<() => void>();
export function setStartGrantAccess(a: StartGrantAccess | undefined): void {
  current = a;
  for (const l of [...listeners]) l();
}
const subscribe = (l: () => void) => { listeners.add(l); return () => { listeners.delete(l); }; };
export const useStartGrantAccess = (): StartGrantAccess | undefined => useSyncExternalStore(subscribe, () => current, () => current);

/** The app's one line: registers the access while this window is the owner's with a device key and a hub to ask. */
export function useRegisterStartGrants(command: Command | undefined, device: Device | undefined, owner: boolean,
  projects: (nodeId: string) => StartGrantProject[]): void {
  // The newest list, read when asked: a new function on every render neither re-registers nor drops the access.
  const projectsNow = useRef(projects);
  projectsNow.current = projects;
  useEffect(() => {
    if (!command || !device || !owner) return undefined;
    setStartGrantAccess(startGrantAccess(command, device, (n) => projectsNow.current(n)));
    return () => setStartGrantAccess(undefined);
  }, [command, device, owner]);
}

/** ADR-0170 (t-5861 step 4): of `machineIds`, those where agents of `projectId` may start agents now, for Team › "What the leader may
 * do" (the owner's window only; read once per project and set of machines). */
export function useStartsOn(projectId: string, machineIds: readonly string[], refresh = 0): string[] {
  const access = useStartGrantAccess();
  const key = [...new Set(machineIds)].sort().join('\n');
  const [on, setOn] = useState<string[]>([]);
  useEffect(() => {
    if (!access || !key) { setOn([]); return undefined; }
    let live = true;
    const want = projectId.toLowerCase();
    void Promise.all(key.split('\n').map((id) => access.list(id)
      .then((g) => (g.some((x) => x.projectId.toLowerCase() === want) ? id : undefined), () => undefined)))
      .then((found) => { if (live) setOn(found.filter((x): x is string => !!x)); });
    return () => { live = false; };
  }, [access, key, projectId, refresh]);
  return on;
}
