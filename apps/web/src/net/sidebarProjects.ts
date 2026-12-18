// The left list grouped by project (docs/ux/sidebar-projects.md, ADR-0157): the projects the person keeps (added, pinned) and every
// project an agent runs in, as one list of rows. Pinned ones first, by name; then the others: those with a running agent first, then
// those whose agents all stopped or that have none (round 3 close audit, gap 9), each part the one whose newest agent started last
// first (an agent's start or end, never a state change, moves a row, so rows do not jump under the pointer). A project the person took out of their list
// shows no row: its agents are listed under Other agents until they end. An agent that needs you is shown above all this anyway.
// Pure over the fleet and the list.
import type { AgentTileModel } from '../model';
import { folderNameOf, projectKeyOf } from './fleet';
import { matchesAgentNumber } from './agentNumber';
import type { ProjectEntry, ProjectFolderRef, ProjectList } from './projectList';
import { foldProjectId } from '../terminal/typingGrant';

export interface SidebarProject {
  /** The row's key: the project id, or `local:<machine>:<folder>` for an agent whose machine gave no project id. */
  key: string;
  name: string;
  /** Its agents (as `projectKeyOf` groups them), the ones the search keeps. */
  agents: AgentTileModel[];
  pinned: boolean;
  /** In the person's list (added or pinned), not only shown because an agent runs in it. */
  kept: boolean;
  /** Where the person added it from. */
  folders: readonly ProjectFolderRef[];
}
export interface SidebarProjects { pinned: SidebarProject[]; recent: SidebarProject[]; other: AgentTileModel[] }

const compareNames = (a: SidebarProject, b: SidebarProject) =>
  a.name.localeCompare(b.name, undefined, { sensitivity: 'base', numeric: true }) || (a.key < b.key ? -1 : a.key > b.key ? 1 : 0);

/** A project's name for a row: the person's, else the folder's (the agents'), else the last part of a folder it was added from. */
function nameOf(entry: ProjectEntry | undefined, agents: readonly AgentTileModel[], key: string): string {
  if (entry?.name) return entry.name;
  const first = agents[0];
  if (first && folderNameOf(first)) return folderNameOf(first);
  const path = entry?.folders[0]?.path ?? '';
  return path.replace(/[\\/]+$/, '').split(/[\\/]/).pop() || key;
}

const fold = (s: string) => s.toLocaleLowerCase();
const agentMatches = (a: AgentTileModel, q: string) =>
  [a.name, a.id, a.machine, a.project ?? '', a.workspace, a.branch ?? ''].some((x) => fold(x).includes(q)) || matchesAgentNumber(a.id, q);

/**
 * The rows of the left list. `agents` are the live agents to group (closed ones are the caller's: the list shows them apart); `query`
 * keeps the projects whose name has it, whole, and of the others the agents that match it.
 */
export function sidebarProjects(agents: readonly AgentTileModel[], list: ProjectList, query = '', fixed = false): SidebarProjects {
  const q = fold(query.trim());
  const groups = new Map<string, AgentTileModel[]>();
  const ordered = fixed ? [...agents].sort((a, b) => (a.startedMs ?? 0) - (b.startedMs ?? 0)
    || (a.id < b.id ? -1 : a.id > b.id ? 1 : 0)) : agents;
  for (const a of ordered) {
    const key = foldProjectId(projectKeyOf(a));
    const g = groups.get(key);
    if (g) g.push(a); else groups.set(key, [a]);
  }
  const foldedList = new Map<string, { id: string; entry: ProjectEntry }>();
  for (const [id, entry] of list) {
    const k = foldProjectId(id);
    const prev = foldedList.get(k);
    if (!prev || entry.at > prev.entry.at) foldedList.set(k, { id, entry });
  }
  const other: AgentTileModel[] = [];
  const rows: { row: SidebarProject; started: number; running: boolean }[] = [];
  const keys = new Set([...groups.keys(), ...[...foldedList].filter(([, v]) => !v.entry.removed).map(([k]) => k)]);
  for (const key of keys) {
    const listed = foldedList.get(key);
    const entry = listed?.entry;
    const all = groups.get(key) ?? [];
    if (entry?.removed) {
      other.push(...(q ? all.filter((a) => agentMatches(a, q)) : all));
      continue;
    }
    const rowKey = listed?.id ?? (all[0] ? projectKeyOf(all[0]) : key);
    const name = nameOf(entry, all, rowKey);
    const shown = !q || fold(name).includes(q) ? all : all.filter((a) => agentMatches(a, q));
    if (q && shown.length === 0 && !fold(name).includes(q)) continue;
    const started = Math.max(entry?.at ?? 0, ...all.map((a) => a.startedMs ?? 0));
    const running = all.some((a) => !a.closed);
    rows.push({ row: { key: rowKey, name, agents: shown, pinned: !!entry?.pinned, kept: !!entry, folders: entry?.folders ?? [] }, started, running });
  }
  const pinned = rows.filter((r) => r.row.pinned).map((r) => r.row).sort(compareNames);
  const recent = rows.filter((r) => !r.row.pinned)
    .sort((a, b) => fixed ? compareNames(a.row, b.row) : Number(b.running) - Number(a.running) || b.started - a.started || compareNames(a.row, b.row)).map((r) => r.row);
  return { pinned, recent, other };
}
