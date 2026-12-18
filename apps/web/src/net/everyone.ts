// ADR-0192. Match the launch kind (including a shell host), not the name of a program running inside it.
import type { AgentTileModel } from '../model';
import type { Live } from './live';
import type { PersonRole } from './role';
import type { AgentV, MachineModel } from './view';
import { foldProjectId } from './projectIds';
import { kindWords } from './view';
import { TEAM_CHAT_POST_CAPABILITY, TEAM_CHAT_MAX_BYTES } from './teamChatPost';

export const EVERYONE_CAPABILITY = 'mesh.broadcast.v1';
export const dimensions = ['projectIds', 'nodeIds', 'kinds'] as const;
export type Dimension = typeof dimensions[number];
export type Scope = Record<Dimension, string[]>;
export const limits = { projectIds: 64, nodeIds: 32, kinds: 32 };
export const allAgents = (): Scope => ({ projectIds: [], nodeIds: [], kinds: [] });
export interface Draft { scope: Scope; body: string; wake: boolean; deadlineMs: number }
export interface Receipt { id: string; delivered: number; waiting: number }
export interface PastMessage extends Draft { id: string; delivered: number; at: number; name: string }
export interface EveryoneAccess {
  fleet: readonly AgentTileModel[];
  machines: readonly MachineModel[];
  runs?: ReadonlyMap<string, Pick<AgentV, 'launchProjectId'>>;
  history: readonly PastMessage[];
  post: (draft: Draft, key: string) => Promise<Receipt>;
}

export function messageSize(body: string) {
  const text = body.trim();
  const bytes = new TextEncoder().encode(text).length;
  return { text, bytes, valid: bytes > 0 && bytes <= TEAM_CHAT_MAX_BYTES && !text.includes('\0') };
}

export function audience(fleet: EveryoneAccess['fleet'], machines: EveryoneAccess['machines'], scope: Scope, runs?: EveryoneAccess['runs']) {
  const labels = { projectIds: new Map<string, string>(), nodeIds: new Map<string, string>(), kinds: new Map<string, string>() };
  const online = new Set<string>();
  const offline = new Set<string>();
  const waiting = new Set<string>();
  const matches = (dimension: Dimension, id?: string) => !scope[dimension].length || (!!id && scope[dimension].includes(id));
  for (const m of machines) {
    labels.nodeIds.set(m.id, m.name);
    if (!matches('nodeIds', m.id)) continue;
    if (!m.online) { offline.add(m.id); continue; }
    if (m.capabilities?.some(c => c === EVERYONE_CAPABILITY || c === TEAM_CHAT_POST_CAPABILITY)) online.add(m.id);
  }
  const reached = new Set<string>();
  let count = 0;
  let matched = 0;
  for (const a of fleet) {
    if (a.closed || a.interrupted) continue;
    const id = runs?.get(a.id)?.launchProjectId ?? a.projectId;
    const project = id && foldProjectId(id);
    if (project) {
      const label = a.projectId && foldProjectId(a.projectId) === project ? a.project : undefined;
      labels.projectIds.set(project, label || labels.projectIds.get(project) || project);
    }
    const kind = a.hostKind || a.kind;
    if (kind) labels.kinds.set(kind, kindWords(kind));
    if (!a.machineId || !matches('nodeIds', a.machineId) || !matches('projectIds', project) || !matches('kinds', kind)) continue;
    // The hub applies its scope cap before checking links and machine capabilities.
    matched++;
    if (offline.has(a.machineId)) waiting.add(a.machineId);
    if (!online.has(a.machineId)) continue;
    reached.add(a.machineId);
    count++;
  }
  // Keep a disappeared selection visible. Dropping the last id would silently change that filter to All.
  for (const d of dimensions) {
    for (const id of scope[d]) if (!labels[d].has(id)) labels[d].set(id, d === 'kinds' ? kindWords(id) : id);
    const seen = new Set<string>();
    const repeated = new Set<string>();
    for (const name of labels[d].values()) {
      if (seen.has(name)) repeated.add(name);
      seen.add(name);
    }
    for (const [id, name] of labels[d]) if (repeated.has(name)) labels[d].set(id, name + ' · ' + id);
  }
  return { labels, count, matched, machines: reached.size, offline: waiting.size };
}

export function canMessageEveryone(role: PersonRole, connected: boolean, capabilities: readonly string[]) {
  return connected && role === 'owner' && capabilities.includes(EVERYONE_CAPABILITY);
}

export function everyonePost(command: Live['command']): EveryoneAccess['post'] {
  return async (draft, key) => {
    const { broadcastPosted: reply } = await command('', { broadcastPost: draft }, key);
    if (!reply?.broadcastId) throw { code: 'protocol.invalid_message' };
    return { id: reply.broadcastId, delivered: reply.deliveredTo ?? 0, waiting: reply.waitingNodes ?? 0 };
  };
}
