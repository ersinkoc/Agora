// ADR-0067 rung 2: where a phone-sized window is, from the address. Pure: the screens draw what this decides.
import { type AgentTileModel, machineKey, sortFleet } from '../model';
import { attentionList, decidableInline } from '../net/fleet';
import type { ApprovalModel, MachineModel } from '../net/view';
import { boardPageOf, projectPageSegment, type BoardPage } from '../shell/projectPage';
import { machinesFleetPageOfHash } from '../shell/machineItem';

export { PHONE_QUERY } from './width';

// The phone's screens: the list (what needs you, then the machines and their agents) and one agent. Anything else in the address is
// a page the window already has (machines, this device, audit, the gallery).
export type PhoneScreen = { kind: 'home' } | { kind: 'review'; id: string } | { kind: 'needs' } | { kind: 'agents' } | { kind: 'agent'; id: string } | { kind: 'approval'; id: string } | { kind: 'preview' } | { kind: 'office'; flat?: true } | { kind: 'more' } | { kind: 'details'; tab: PhoneDetailsTab; item?: string; message?: string; project?: string; page?: BoardPage } | { kind: 'page' };

// The side panel's deep subjects (the board, Team chat, Changes, Clipboard, Usage) as screens of their own: a phone has no side panel (visual pass
// 2026-11; Changes from t-4421, More's second row).
export type PhoneDetailsTab = 'board' | 'messages' | 'changes' | 'clipboard' | 'usage';
export const PHONE_DETAILS: Readonly<Record<PhoneDetailsTab, string>> = { board: '#/board', messages: '#/messages', changes: '#/changes', clipboard: '#/clipboard', usage: '#/usage' };
// t-6063: Team chat on a phone is the window's mailbox as a stack: `#/messages` lists its folders, rooms and direct threads,
// `#/messages/<folder>` is one of them (the window's `chat` item: `all`, `to-me`, `chan:<name>`, a room's or a thread's key, an agent),
// and `#/messages/<folder>/<message>` one message in it (the mailbox's message key).
export const chatHash = (item: string, message?: string) =>
  `${PHONE_DETAILS.messages}/${encodeURIComponent(item)}${message === undefined ? '' : `/${encodeURIComponent(message)}`}`;
export const PHONE_PREVIEW = '#/preview';
// t-4269: Needs you and Agents, screens of their own; S7a (t-11055): Agents is a place of the bar and Needs you is Home's "N more".
export const PHONE_NEEDS = '#/needs';
export const PHONE_AGENTS = '#/agents';
// The 3D Office as a screen of its own (the maintainer's option (b), 2026-12-06): it shows where agents work and who needs you, and its
// Answer opens the agent's own screen, whose cards and bar answer. It is no second place to answer.
export const PHONE_OFFICE = '#/office';
// t-12473: the window's address of the flat map (Machines' Map tab) is the same screen on its flat half.
export const PHONE_FLAT_MAP = '#/machines/map';
// t-4421 (the frame `phoneMore`): More is a page of its own; S7a (t-11055) reaches it from Home's header until S7d removes it.
export const PHONE_MORE = '#/more';
// t-16326: More's Back leads to the project's page its ⋯ was pressed on; from anywhere else, and by a link, to Home. The page is kept in
// More's own history entry, so a later More reached another way knows nothing of it.
const PROJECT_PAGE = /^#\/(board|projects)(\/|$)/;
export function openedMoreFrom(hash: string): void {
  if (!PROJECT_PAGE.test(hash)) return;
  // Before the page's own listener, which draws More at once.
  window.addEventListener('hashchange', () => {
    if (window.location.hash === PHONE_MORE) window.history.replaceState({ ...window.history.state, moreFrom: hash }, '');
  }, { capture: true, once: true });
}
export function moreBack(): string | undefined {
  const from: unknown = window.history.state?.moreFrom;
  return typeof from === 'string' && PROJECT_PAGE.test(from) ? from : undefined;
}

function decode(s: string): string | undefined {
  try { return decodeURIComponent(s); } catch { return undefined; }
}

/** S7b (t-11055): a project's tab on the phone, written as the window writes it (`addressOfPlace`), so a link works in both. */
export function phoneProjectHash(projectId: string, page: BoardPage): string {
  const segment = projectPageSegment(page === 'columns' ? 'tasks' : page);
  return `#/projects/${encodeURIComponent(projectId)}${segment ? `/${segment}` : ''}`;
}

export function phoneScreen(hash: string): PhoneScreen {
  if (machinesFleetPageOfHash(hash)) return { kind: 'page' };
  if (hash === '' || hash === '#' || hash === '#/') return { kind: 'home' };
  if (hash.startsWith('#/agent/')) { const id = decode(hash.slice('#/agent/'.length)); return id ? { kind: 'agent', id } : { kind: 'home' }; }
  // ADR-0046: a notice about an approval links to `#/approvals/<node>%2F<id>`.
  if (hash.startsWith('#/approvals/')) { const id = decode(hash.slice('#/approvals/'.length)); return id ? { kind: 'approval', id } : { kind: 'home' }; }
  // t-19180: the window's address of one report in Review; Home's other items are on the phone's Home itself.
  if (hash.startsWith('#/home/review/')) { const id = decode(hash.slice('#/home/review/'.length)); return id ? { kind: 'review', id } : { kind: 'home' }; }
  if (/^#\/(settings|device|catalog)(?:\/|$)/.test(hash) || hash === '#/theme') return { kind: 'page' };
  if (hash === '#/board/flow') return { kind: 'details', tab: 'board', item: 'flow' };
  // S7b (t-11055): the window's project address (`#/projects/<id>[/<tab>]`, t-11500) opens that project and tab on the phone too; a bare
  // `#/projects` is the Projects place, as `#/board` is. A project with no tab named is its Overview, as in the window.
  if (hash === '#/projects' || hash.startsWith('#/projects/')) {
    const [rawId, rawTab, ...rest] = hash.slice('#/projects/'.length).split('/');
    const project = hash === '#/projects' || rest.length > 0 ? undefined : decode(rawId ?? '');
    if (!project) return { kind: 'details', tab: 'board' };
    const page = rawTab === undefined || rawTab === '' ? 'overview' : boardPageOf(decode(rawTab));
    return page ? { kind: 'details', tab: 'board', project, page } : { kind: 'details', tab: 'board', project };
  }
  if (hash === PHONE_PREVIEW) return { kind: 'preview' };
  if (hash === PHONE_NEEDS) return { kind: 'needs' };
  if (hash === PHONE_AGENTS) return { kind: 'agents' };
  if (hash === PHONE_OFFICE) return { kind: 'office' };
  if (hash === PHONE_FLAT_MAP) return { kind: 'office', flat: true };
  if (hash === PHONE_MORE) return { kind: 'more' };
  if (hash.startsWith(`${PHONE_DETAILS.messages}/`)) {
    const [rawItem = '', rawMessage, ...rest] = hash.slice(PHONE_DETAILS.messages.length + 1).split('/');
    const item = decode(rawItem);
    if (!item) return { kind: 'details', tab: 'messages' };
    const message = rawMessage === undefined || rest.length > 0 ? undefined : decode(rawMessage);
    return message ? { kind: 'details', tab: 'messages', item, message } : { kind: 'details', tab: 'messages', item };
  }
  const details = (Object.keys(PHONE_DETAILS) as PhoneDetailsTab[]).find((tab) => PHONE_DETAILS[tab] === hash);
  if (details) return { kind: 'details', tab: details };
  if (/^#\/(machines|audit|gallery|demo)$/.test(hash)) return { kind: 'page' };
  return { kind: 'home' };
}

// Where Back goes: a screen opened from More (Changes, Usage, the 3D Office) back to More (t-4421); a Team chat folder back to Team
// chat's folders and a message back to its folder (t-6063); an agent, the Clipboard (opened from an agent, whose screen
// App remembers), More itself and every page back to the list. Projects and Team chat's folders are places of the bar (S7a, t-11055).
export function backOf(screen: PhoneScreen): string | undefined {
  if (screen.kind === 'home') return undefined;
  if (screen.kind === 'details' && screen.tab === 'messages' && screen.item !== undefined) {
    return screen.message !== undefined ? chatHash(screen.item) : PHONE_DETAILS.messages;
  }
  return screen.kind === 'office' || (screen.kind === 'details' && (screen.tab === 'changes' || screen.tab === 'usage')) ? PHONE_MORE : '#/';
}

/** The addresses of this visit, as far as the flat map's Back needs them: where the person was before they opened it. */
export interface Trail { at: string; before?: string; mapFrom?: string }
/** The trail after the window went to `hash`. A return to the map from an agent opened on it keeps where the map was opened from. */
export function followHash(trail: Trail, hash: string): Trail {
  if (trail.at === hash) return trail;
  const back = trail.before === PHONE_FLAT_MAP && trail.at.startsWith('#/agent/');
  const mapFrom = hash === PHONE_FLAT_MAP && !back ? trail.at || '#/' : trail.mapFrom;
  return { at: hash, before: trail.at, mapFrom };
}

export const agentHash = (id: string) => `#/agent/${encodeURIComponent(id)}`;

// A notice's link opens the agent that asks, once the window knows the approval. One already answered (or unknown) opens the list,
// where whatever still waits is first. `undefined`: nothing to do yet (the fleet has not arrived).
export function approvalRedirect(screen: PhoneScreen, approvals: readonly ApprovalModel[], loaded: boolean): string | undefined {
  if (screen.kind !== 'approval') return undefined;
  const a = approvals.find((x) => x.id === screen.id);
  if (a) return agentHash(a.agentId);
  return loaded ? '#/' : undefined;
}

// What needs you, in the order to answer it: requests to approve (soonest to expire first), then agents waiting on you that have no
// request open (longest waiting first).
export type NeedsItem = { kind: 'approval'; approval: ApprovalModel; agent?: AgentTileModel } | { kind: 'agent'; agent: AgentTileModel };
export function needsYou(approvals: readonly ApprovalModel[], fleet: readonly AgentTileModel[]): NeedsItem[] {
  // ONE ordering for the whole window: the fleet console's (a request with no expiry never takes over from one about to lapse).
  return attentionList(approvals, fleet).flatMap((it): NeedsItem[] => it.kind === 'approval' ? [{ kind: 'approval', approval: it.approval, agent: it.agent }] : it.kind === 'agent' ? [{ kind: 'agent', agent: it.agent }] : []);
}

// The machines with their agents, most urgent first inside each; online machines first, then by name. A machine the fleet names but the hub has not
// listed (demo data, a machine that left) still gets its group.
export interface MachineGroup { id: string; name: string; online: boolean; agents: AgentTileModel[] }
export function byMachine(fleet: readonly AgentTileModel[], machines: readonly MachineModel[]): MachineGroup[] {
  const groups = new Map<string, MachineGroup>(machines.map((m) => [m.id, { id: m.id, name: m.name, online: m.online, agents: [] }]));
  // Closed agents come last in their machine, where they stay until cleared.
  for (const a of [...sortFleet(fleet.filter((x) => !x.closed)), ...fleet.filter((x) => x.closed)]) {
    const key = machineKey(a);
    // A display name is a fallback only for agents without a machine ID.
    let g = groups.get(key) ?? ((a.machineId ?? a.workspaceRef?.node) === undefined ? [...groups.values()].find((x) => x.name === key) : undefined);
    if (!g) { g = { id: key, name: a.machine || key, online: true, agents: [] }; groups.set(key, g); }
    g.agents.push(a);
  }
  return [...groups.values()].sort((a, b) => Number(b.online) - Number(a.online) || a.name.localeCompare(b.name));
}

// What the bar at the bottom of the screen offers for the first thing that needs you. A plain yes or no that can be read whole there
// (the fleet console's rule, `decidableInline`: never a request to start an agent, never long or structured text) is answered in
// place; every other request, an agent that waits and a machine that asks to join (always its full card, ADR-0065) is only reviewed.
export type Dock =
  | { kind: 'answer'; approval: ApprovalModel; agent?: AgentTileModel }
  | { kind: 'review'; approval: ApprovalModel; agent?: AgentTileModel }
  | { kind: 'agent'; agent: AgentTileModel }
  | { kind: 'pair'; count: number };
export function dockOf(needs: readonly NeedsItem[], pairs = 0): { dock?: Dock; count: number } {
  const count = needs.length + pairs;
  const first = needs[0];
  if (!first) return { dock: pairs > 0 ? { kind: 'pair', count: pairs } : undefined, count };
  if (first.kind === 'agent') return { dock: first, count };
  return { dock: { kind: decidableInline(first.approval) ? 'answer' : 'review', approval: first.approval, agent: first.agent }, count };
}
