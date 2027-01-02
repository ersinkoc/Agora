// The fleet console's data (docs/ux/visual-language.md, "Glance"): what needs you, what works, what finished, what failed and which
// machines are online, derived from the state the window already has. Pure: no DOM, no clock (the caller passes `now`), no state of its
// own. Everything here is one pass over the list (plus one sort), so the console memoises it on the list and a 500-agent fleet costs
// about as much as drawing one row.
import { type AgentTileModel, type UiState, endedWithError, machineKey } from '../model';
import { foldProjectId } from '../terminal/typingGrant';
import { inUnit } from './time';
import { detailText, saysNothing } from './tool';
import type { FlowEnd } from './flowEnds';
import type { PairCard } from './pairing';
import { type ApprovalModel, type MachineModel, visible } from './view';

// The five questions of the header strip. `needs-you`, `working`, `finished` and `failed` filter the tiles; machines link to their page.
export type FleetFilter = 'needs-you' | 'working' | 'finished' | 'failed';
export const FLEET_FILTERS: readonly FleetFilter[] = ['needs-you', 'working', 'finished', 'failed'];

// An agent whose program was running when its machine stopped is neither finished nor failed: it has its own words (ADR-0060).
const stopped = (a: AgentTileModel) => !!a.closed && !!a.interrupted;

// The one bucket an agent counts in. Idle and unknown agents have none: the strip answers five questions, not every state.
export function bucketOf(a: AgentTileModel): FleetFilter | undefined {
  if (endedWithError(a)) return 'failed';
  if (a.closed) return stopped(a) ? undefined : 'finished';
  if (a.state === 'needs-you') return 'needs-you';
  if (a.state === 'working') return 'working';
  if (a.state === 'finished') return 'finished';
  return undefined;
}

// Most urgent first: needs you, working, failed (it wants a look), idle, finished, unknown. One rank per agent, so a sort never calls
// back into the model.
const RANK: Record<UiState, number> = { 'needs-you': 0, working: 1, idle: 3, finished: 4, unknown: 5 };
export const rankOf = (a: AgentTileModel): number => (endedWithError(a) ? 2 : a.closed ? (stopped(a) ? 3 : 4) : RANK[a.state]);

// Home's groups (ADR-0024 Amendment B, K6; Amendment C, t-11053): what waits for you, what works, what ended (finished or failed: it
// may want a look) and what is quiet (stopped with its machine, idle or not known). An agent that waits for you is not counted as working,
// as the status bar does not. Each keeps the urgency order inside; an empty group is left out.
export type HomeGroup = 'waiting' | 'working' | 'ended' | 'quiet';
export const HOME_GROUPS: readonly HomeGroup[] = ['waiting', 'working', 'ended', 'quiet'];
export function homeGroupOf(a: AgentTileModel): HomeGroup {
  const b = bucketOf(a);
  return b === 'needs-you' ? 'waiting' : b === 'working' ? 'working' : b === 'finished' || b === 'failed' ? 'ended' : 'quiet';
}
/** F518767: the agents known to work, and those that worked when their machine went away: what these do now nobody knows. One rule for
 *  every count of working agents a person reads (Home, the status bar, a group's head). An agent that waits for the person is neither. */
export function workingCounts(list: readonly Pick<AgentTileModel, 'state' | 'closed' | 'away'>[]): { working: number; away: number } {
  const c = { working: 0, away: 0 };
  for (const a of list) if (a.state === 'working' && !a.closed) c[a.away ? 'away' : 'working']++;
  return c;
}
/** t-19505: the idle agents whose started programs still compute. They stay in every count of idle ones; this is said beside it. */
export const backgroundCount = (list: readonly Pick<AgentTileModel, 'background'>[]): number => list.reduce((n, a) => n + (a.background ? 1 : 0), 0);

/** t-17929, t-17930: what an agent does now, for a glance. `idle`: it runs, its machine is connected, it is not at work and it does not wait
 *  for the person; one that finished its turn and was not looked at yet (`finished` while it runs) stands idle too, and a plain shell never
 *  does (it takes no work). `away`: its machine is away, so nobody knows. None: it ended, or its state is not known. One rule for the
 *  rail's ring and for the notice. */
export type FleetPart = 'working' | 'idle' | 'waiting' | 'away';
export function fleetPart(a: Pick<AgentTileModel, 'state' | 'closed' | 'away' | 'kind'>): FleetPart | undefined {
  if (a.closed || (a.kind === 'shell' && a.state !== 'working' && a.state !== 'needs-you')) return undefined;
  if (a.away) return 'away';
  return a.state === 'working' ? 'working' : a.state === 'needs-you' ? 'waiting' : a.state === 'unknown' ? undefined : 'idle';
}
/** How many agents each part has; `working` is `workingCounts`' number, so no two counts a person reads disagree. */
export function fleetParts(list: readonly Pick<AgentTileModel, 'state' | 'closed' | 'away' | 'kind'>[]): Record<FleetPart, number> {
  const c: Record<FleetPart, number> = { working: 0, idle: 0, waiting: 0, away: 0 };
  for (const a of list) { const p = fleetPart(a); if (p) c[p]++; }
  return c;
}
/** The same agents in the same order, those of an away machine last. */
export const awayLast = <A extends Pick<AgentTileModel, 'away'>>(list: readonly A[]): A[] => [...list.filter((a) => !a.away), ...list.filter((a) => a.away)];

export function homeGroups(list: readonly AgentTileModel[]): { key: HomeGroup; agents: AgentTileModel[] }[] {
  const by = new Map<HomeGroup, AgentTileModel[]>(HOME_GROUPS.map((g) => [g, []]));
  for (const a of sortByUrgency(list)) by.get(homeGroupOf(a))?.push(a);
  return HOME_GROUPS.map((key) => ({ key, agents: key === 'working' ? awayLast(by.get(key) ?? []) : by.get(key) ?? [] })).filter((g) => g.agents.length > 0);
}

// Stable: agents of one rank keep the order they came in, so a tile never jumps when something else changes.
export function sortByUrgency(list: readonly AgentTileModel[]): AgentTileModel[] {
  const keyed = list.map((a, i) => ({ a, r: rankOf(a), i }));
  keyed.sort((x, y) => x.r - y.r || x.i - y.i);
  return keyed.map((k) => k.a);
}

// One request, or one agent that waits without a request open (it asks in its terminal).
export type AttentionItem =
  | { kind: 'approval'; key: string; approval: ApprovalModel; agent?: AgentTileModel; sinceMs?: number }
  | { kind: 'agent'; key: string; agent: AgentTileModel; sinceMs?: number }
  // ADR-0065: a machine that asks to join. It is always reviewed in its full card: the owner compares the number, so it has no inline answer.
  | { kind: 'pair'; key: string; card: PairCard };
// t-15686: what the window's title, sounds and notifications tell of: the above, and the owner's flows that end soon or have ended.
export type NoticeItem = AttentionItem | { kind: 'flow'; key: string; end: FlowEnd };

// What needs the user, most urgent first: requests that will lapse soonest, then requests without a known expiry, then agents waiting
// in their terminals, each group the longest-waiting first. An agent with a request open is one thing that needs you, not two.
export function attentionList(approvals: readonly ApprovalModel[], fleet: readonly AgentTileModel[], pairs: readonly PairCard[] = []): AttentionItem[] {
  const byId = new Map<string, AgentTileModel>();
  for (const a of fleet) byId.set(a.id, a);
  const asking = new Set<string>();
  const asks: { item: AttentionItem; expires: number; since: number; i: number }[] = [];
  approvals.forEach((approval, i) => {
    const agent = byId.get(approval.agentId);
    asking.add(approval.agentId);
    asks.push({ item: { kind: 'approval', key: approval.id, approval, agent, sinceMs: agent?.since }, expires: approval.expiresAtMs > 0 ? approval.expiresAtMs : Infinity, since: agent?.since ?? Infinity, i });
  });
  // A request to join lapses in minutes and waits for a person at another screen: it sorts among the requests by when it runs out.
  pairs.forEach((card, i) => asks.push({ item: { kind: 'pair', key: `pair:${card.id}`, card }, expires: card.expiresMs > 0 ? card.expiresMs : Infinity, since: Infinity, i: approvals.length + i }));
  asks.sort((x, y) => x.expires - y.expires || x.since - y.since || x.i - y.i);
  const waiting: { item: AttentionItem; since: number; i: number }[] = [];
  fleet.forEach((a, i) => {
    if (a.state === 'needs-you' && !a.closed && !asking.has(a.id)) waiting.push({ item: { kind: 'agent', key: a.id, agent: a, sinceMs: a.since }, since: a.since ?? Infinity, i });
  });
  waiting.sort((x, y) => x.since - y.since || x.i - y.i);
  return [...asks.map((x) => x.item), ...waiting.map((x) => x.item)];
}

// Approve or Deny in the row only where the request is a plain yes or no that needs no reading, and the row shows ALL of it: no start
// request (it carries a folder, a prompt and settings), no settings, one line each of action and detail, no structured text the agent wrote
// (also not one shown as it came, where a key may stand twice), no character that is invisible or changes how the text looks, and no more
// than INLINE_MAX characters in all (the text as the row writes it, "action · detail"). The row never cuts or clamps what it shows for such
// a request, it grows to hold it. Anything else is opened in the full card, where it is read in full before it is answered: a decision is
// never taken on text that was cut or hidden.
export const INLINE_MAX = 120;
export const askLine = (action: string, detail: string): string => (detail ? `${action} · ${detail}` : action);
export function decidableInline(a: ApprovalModel): boolean {
  if (a.start || a.skip || a.skipUnknown) return false; // read whole in its own card (ADR-0090 Amendment A)
  // ADR-0101: a request that offers only an answer the agent remembers has no plain Allow; it is answered in its full card.
  if (a.always?.only) return false;
  // Whitespace tricks (a tab, a no-break or wide space) can lay out text differently from how it reads: not plain.
  const oneLine = (s: string) => !/[\r\n\t\u00a0\u1680\u2000-\u200a\u202f\u205f\u3000]/.test(s) && visible(s) === s;
  if (!a.action.trim() || !oneLine(a.action) || saysNothing(a)) return false;
  if (a.detail && (!oneLine(a.detail) || a.detail.trimStart().startsWith('{') || detailText(a.detail) !== a.detail)) return false;
  return askLine(a.action, a.detail).length <= INLINE_MAX;
}

// Many agents asking for the same thing are one row with a count (a stack of identical Allow buttons invites approving by reflex): each is
// reviewed on its own. The agent's kind is the first part of its name ("claude · amber").
export const SAME_ASK_MIN = 6;
export type AttentionRow = { kind: 'one'; item: AttentionItem } | { kind: 'many'; key: string; items: AttentionItem[]; agentKind: string; machine: string; ask: string };
const kindOf = (name: string): string => (name.split(' · ')[0] ?? name).trim();
// What makes two rows the same: everything the row shows. The kind of request, the whole action and detail as written, the machine, the
// project and the agent's kind. A request to start an agent is never the same as another (its folder, prompt and settings are read in the
// full card), and neither is anything whose machine is not known (the label could not say where). `undefined`: it stands alone.
function sameKey(it: AttentionItem): { key: string; agentKind: string; machine: string; ask: string } | undefined {
  if (it.kind === 'pair' || (it.kind === 'approval' && (it.approval.start || it.approval.skip || it.approval.skipUnknown))) return undefined;
  const agent = it.agent;
  const machine = (agent?.machine || (it.kind === 'approval' ? it.approval.machineName : '') || '').trim();
  if (!machine) return undefined;
  const project = (agent ? agent.project || agent.workspace : '') || '';
  const agentKind = kindOf(agent?.name || (it.kind === 'approval' ? it.approval.agentName : '') || '');
  const what = it.kind === 'approval' ? `request\u0001${it.approval.action}\u0001${it.approval.detail}` : 'terminal';
  const ask = it.kind === 'approval' ? askLine(it.approval.action, it.approval.detail) : '';
  // The same machine is the same enrollment, not the same name: two machines may share a host name (F860).
  const machineId = agent?.machineId || (it.kind === 'approval' ? it.approval.node : '') || machine;
  return { key: [what, machineId, project, agentKind].join('\u0002'), agentKind, machine, ask };
}
export function collapseAttention(items: readonly AttentionItem[], min = SAME_ASK_MIN): AttentionRow[] {
  const keyed = items.map((it) => ({ it, same: sameKey(it) }));
  const count = new Map<string, number>();
  for (const k of keyed) if (k.same) count.set(k.same.key, (count.get(k.same.key) ?? 0) + 1);
  const out: AttentionRow[] = [];
  const seen = new Map<string, Extract<AttentionRow, { kind: 'many' }>>();
  for (const { it, same } of keyed) {
    if (!same || (count.get(same.key) ?? 0) < min) { out.push({ kind: 'one', item: it }); continue; }
    const g = seen.get(same.key);
    if (g) g.items.push(it);
    else { const row = { kind: 'many' as const, key: same.key, items: [it], agentKind: same.agentKind, machine: same.machine, ask: same.ask }; seen.set(same.key, row); out.push(row); }
  }
  return out;
}

// Home still shows away agents last in Working. The console strip and its filter list only those known to be working.
function stripBucket(a: AgentTileModel): FleetFilter | undefined {
  const b = bucketOf(a);
  return b === 'working' && a.away ? undefined : b;
}

export interface FleetCounts {
  needs: number; // things that need the user (requests, plus agents waiting without one)
  working: number;
  finished: number;
  failed: number;
  agents: number; // every agent counted, closed ones included
  machinesOnline: number;
  machinesTotal: number;
}

export function fleetCounts(fleet: readonly AgentTileModel[], approvals: readonly ApprovalModel[], machines: readonly MachineModel[], pairs = 0): FleetCounts {
  const c: FleetCounts = { needs: 0, working: 0, finished: 0, failed: 0, agents: fleet.length, machinesOnline: 0, machinesTotal: machines.length };
  // One row per request, plus one per agent waiting in its terminal with no request open: the same number as the attention list.
  const asking = new Set<string>();
  for (const x of approvals) asking.add(x.agentId);
  c.needs = approvals.length + pairs;
  for (const a of fleet) {
    const b = stripBucket(a);
    if (b === 'needs-you') { if (!asking.has(a.id)) c.needs++; }
    else if (b === 'working') c.working++;
    else if (b === 'finished') c.finished++;
    else if (b === 'failed') c.failed++;
  }
  for (const m of machines) if (m.online) c.machinesOnline++;
  return c;
}

export const matchesFilter = (a: AgentTileModel, f: FleetFilter | undefined): boolean => !f || stripBucket(a) === f;

// How the fleet is grouped, in the console and in the agent list (one choice for both, remembered per device): by machine, by project (the
// machine-independent project identity, so the same project on several machines is one group), by the kind of agent, or by state.
export type GroupBy = 'machine' | 'project' | 'kind' | 'state';
export const GROUP_BYS: readonly GroupBy[] = ['machine', 'project', 'kind', 'state'];

// The kind of agent ("claude", "codex", "wrongstack"). The window names an agent `<kind> · <accent>` from the kind the node reported, so the
// name carries it when the model does not; an agent without either has no kind.
export function agentKindOf(a: Pick<AgentTileModel, 'kind' | 'name'>): string {
  if (a.kind) return a.kind;
  const at = a.name.indexOf(' · ');
  return at > 0 ? a.name.slice(0, at) : '';
}

// The state group an agent sits in: what needs you, what works, what waits, what ended well, what ended badly.
export type StateGroup = 'needs-you' | 'working' | 'idle' | 'finished' | 'failed';
export const STATE_GROUPS: readonly StateGroup[] = ['needs-you', 'working', 'idle', 'finished', 'failed'];
export function stateGroupOf(a: AgentTileModel): StateGroup {
  const b = bucketOf(a);
  if (b) return b;
  return 'idle'; // idle, unknown and stopped-by-restart agents wait
}

// The project identity of an agent: the hub's project id, which is the same on every machine that has the project (it comes from the
// repository's normalised remote and root commit, events.proto). An agent without one is only ever grouped with agents of the same machine
// and folder name: two folders that merely share a name on different machines are different projects.
// What an agent without a project name is called: the last part of its folder. Never empty unless the agent has no folder at all.
export const folderNameOf = (a: AgentTileModel): string => a.project || a.workspace.replace(/[\\/]+$/, '').split(/[\\/]/).pop() || '';
export const projectKeyOf = (a: AgentTileModel): string => a.projectId ?? (folderNameOf(a) ? `local:${machineKey(a)}:${folderNameOf(a)}` : '');

export interface ProjectSpread { machines: string[]; agents: number; changing: number }
// For each project id: the machines it is open on (names, in first-seen order), how many live agents work in it, and on how many machines
// agents have uncommitted changes in it. Only agents that carry the hub's project id count: nothing is guessed from folder names.
export function projectSpread(fleet: readonly AgentTileModel[]): Map<string, ProjectSpread> {
  const out = new Map<string, ProjectSpread & { changed: Set<string>; seen: Set<string> }>();
  for (const a of fleet) {
    if (!a.projectId || a.closed) continue;
    const key = foldProjectId(a.projectId);
    let e = out.get(key);
    if (!e) { e = { machines: [], agents: 0, changing: 0, changed: new Set(), seen: new Set() }; out.set(key, e); }
    const m = machineKey(a);
    if (!e.seen.has(m)) { e.seen.add(m); e.machines.push(a.machine || m); }
    e.agents++;
    if ((a.filesChanged ?? 0) > 0) e.changed.add(m);
  }
  const res = new Map<string, ProjectSpread>();
  for (const [k, e] of out) res.set(k, { machines: e.machines, agents: e.agents, changing: e.changed.size });
  return res;
}
// "Same project" is only said when the project really is on more than one machine.
export const sharedAcross = (spread: ProjectSpread | undefined): spread is ProjectSpread => !!spread && spread.machines.length > 1;
export interface FleetGroup {
  key: string;
  name: string;
  labelKey?: string; // a group that is named by the window (a state), not by the data
  machine?: MachineModel; // for a machine group: its health, to say "offline" and since when
  online: boolean;
  agents: AgentTileModel[];
}

// Tiles grouped by machine or by project, most urgent first inside each group; groups with something that needs the user first, then
// the rest by name (online machines before offline ones). `sorted` must already be in urgency order (`sortByUrgency`): groups are filled
// in one pass and keep it. A machine group is made for every machine the hub lists, even with no agent in it (so an offline machine and a
// new one are seen), but not while a filter is on: then only groups with a match are shown.
export function groupFleet(sorted: readonly AgentTileModel[], machines: readonly MachineModel[], by: GroupBy, filter?: FleetFilter): FleetGroup[] {
  const groups = new Map<string, FleetGroup>();
  const byMachineName = new Map<string, FleetGroup>();
  if (by === 'machine') {
    for (const m of machines) {
      const g: FleetGroup = { key: m.id, name: m.name, machine: m, online: m.online, agents: [] };
      groups.set(m.id, g);
      byMachineName.set(m.name, g);
    }
  }
  for (const a of sorted) {
    if (!matchesFilter(a, filter)) continue;
    let g: FleetGroup | undefined;
    if (by === 'machine') {
      const key = machineKey(a);
      // A display name is a fallback only for agents without a machine ID.
      g = groups.get(key) ?? ((a.machineId ?? a.workspaceRef?.node) === undefined ? byMachineName.get(key) : undefined);
      if (!g) { g = { key, name: a.machine || key, online: true, agents: [] }; groups.set(key, g); }
    } else if (by === 'project') {
      const key = projectKeyOf(a);
      g = groups.get(key);
      if (!g) { g = { key, name: folderNameOf(a), online: true, agents: [] }; groups.set(key, g); }
    } else if (by === 'kind') {
      const key = agentKindOf(a);
      g = groups.get(key);
      if (!g) { g = { key, name: visible(key), online: true, agents: [] }; groups.set(key, g); }
    } else {
      const key = stateGroupOf(a);
      g = groups.get(key);
      if (!g) { g = { key, name: '', labelKey: `state-${key}`, online: true, agents: [] }; groups.set(key, g); }
    }
    g.agents.push(a);
  }
  const list = [...groups.values()].filter((g) => !filter || g.agents.length > 0);
  // Only "needs you" lifts a group; a group does not move because one of its agents started or stopped working (F861).
  const urgency = (g: FleetGroup) => (g.agents[0] && rankOf(g.agents[0]) === 0 ? 0 : 1);
  // The project without a name comes last whatever its agents are doing: it is a leftover, not a place.
  const leftover = (g: FleetGroup) => (by === 'project' || by === 'kind') && g.name === '';
  // States keep their fixed order (what needs you first); the others sort as before.
  if (by === 'state') return list.sort((x, y) => STATE_GROUPS.indexOf(x.key as StateGroup) - STATE_GROUPS.indexOf(y.key as StateGroup));
  return list.sort((x, y) => Number(leftover(x)) - Number(leftover(y)) || Number(y.online) - Number(x.online) || urgency(x) - urgency(y) || x.name.localeCompare(y.name));
}

// The last line of an agent's terminal that says something: its one-line current activity. Empty when the client has no preview of the
// terminal (the hub does not send one yet), and then the tile shows what it does have instead; nothing is invented.
export function lastLine(preview: string): string {
  if (!preview) return '';
  const lines = preview.split('\n');
  for (let i = lines.length - 1; i >= 0; i--) {
    const line = (lines[i] as string).trim();
    if (line) return line;
  }
  return '';
}

// Everything the console draws, in one memoisable value.
export interface FleetView {
  sorted: AgentTileModel[];
  counts: FleetCounts;
  attention: AttentionItem[];
}
export function fleetView(fleet: readonly AgentTileModel[], approvals: readonly ApprovalModel[], machines: readonly MachineModel[], pairs: readonly PairCard[] = []): FleetView {
  return { sorted: sortByUrgency(fleet), counts: fleetCounts(fleet, approvals, machines, pairs.length), attention: attentionList(approvals, fleet, pairs) };
}

// What the page shows when it has no fleet to draw (the choice of "teach", "wait" or "say it is down"):
//  - `connecting`: the link is still coming up and nothing is known, so it must not say "no machines" yet;
//  - `offline`: the hub cannot be reached and nothing is known;
//  - `empty`: a hub with no machine and no agent;
//  - `first-run`: machines are connected, no agent has been started;
//  - undefined: there is a fleet to draw.
export type FleetEmptyKind = 'connecting' | 'offline' | 'empty' | 'first-run';
export function emptyKind(link: 'connecting' | 'live' | 'offline', agents: number, machines: number): FleetEmptyKind | undefined {
  if (agents > 0) return undefined;
  if (machines === 0) return link === 'connecting' ? 'connecting' : link === 'offline' ? 'offline' : 'empty';
  return link === 'live' ? 'first-run' : undefined;
}

// A short span for "in this state for": "40 s", "12 min", "2 h 5 min", "3 d", in the window's language.
export function span(ms: number): string {
  const s = Math.max(0, Math.round(ms / 1000));
  if (s < 60) return inUnit(s, 'second');
  const m = Math.floor(s / 60);
  if (m < 60) return inUnit(m, 'minute');
  const h = Math.floor(m / 60);
  if (h < 24) return m % 60 ? `${inUnit(h, 'hour')} ${inUnit(m % 60, 'minute')}` : inUnit(h, 'hour');
  return inUnit(Math.floor(h / 24), 'day');
}


// ADR-0123: the fleet narrowed to one provider or one model. A pick is `p:<provider id>` or `m:<model>` (the model as the agent names it);
// the choices are the providers and models the agents shown run on, each with how many, most first.
export interface ModelPickChoice { value: string; id: string; count: number }
export function modelPicks(agents: readonly Pick<AgentTileModel, 'provider' | 'model'>[]): { providers: ModelPickChoice[]; models: ModelPickChoice[] } {
  const count = (key: (a: Pick<AgentTileModel, 'provider' | 'model'>) => string, prefix: string) => {
    const m = new Map<string, number>();
    for (const a of agents) { const k = key(a); if (k) m.set(k, (m.get(k) ?? 0) + 1); }
    return [...m].map(([id, n]) => ({ value: `${prefix}${id}`, id, count: n })).sort((x, y) => y.count - x.count || (x.id < y.id ? -1 : 1));
  };
  return { providers: count((a) => a.provider ?? '', 'p:'), models: count((a) => a.model ?? '', 'm:') };
}
export function matchesModelPick(a: Pick<AgentTileModel, 'provider' | 'model'>, pick: string | undefined): boolean {
  if (!pick) return true;
  if (pick.startsWith('p:')) return (a.provider ?? '') === pick.slice(2);
  if (pick.startsWith('m:')) return (a.model ?? '') === pick.slice(2);
  return true;
}
