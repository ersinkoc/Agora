// t-17931: group and order visible agent families without changing an agent's own facts.
import { helperTree, machineKey, type AgentTileModel } from '../model';
import { rankOf, type GroupBy } from './fleet';
import type { SidebarProjects } from './sidebarProjects';

export type HelperRow = { agent: AgentTileModel; depth: number; continuations?: readonly number[]; more?: boolean; children?: boolean; total?: number; waiting?: number; familyRoot?: boolean };
const joinsIn = (by: GroupBy | undefined) => (child: AgentTileModel, parent: AgentTileModel) =>
  !child.closed && !parent.closed && (by !== 'machine' || machineKey(child) === machineKey(parent))
  && (by !== 'state' || (child.state !== 'needs-you' && parent.state !== 'needs-you'));

export const familyOrder = (agents: readonly AgentTileModel[], by?: GroupBy) => helperTree(agents, joinsIn(by));

/** Attention belongs to the family: an idle starter's waiting helper must not sink below ordinary work. */
export function familyAttentionOrder(agents: readonly AgentTileModel[], by?: GroupBy, folded: (id: string) => boolean = () => false, urgentFirst = true): AgentTileModel[] {
  const families: { agents: AgentTileModel[]; rank: number; position: number }[] = [];
  const hidden = new Map<string, boolean>();
  let root = '';
  for (const row of familyOrder(agents, by)) {
    if (row.depth === 0) { families.push({ agents: [], rank: Infinity, position: families.length }); root = row.agent.id; }
    const family = families[families.length - 1]!;
    const parent = row.depth > 0 ? row.agent.parentId : undefined;
    const blocked = !!parent && (!!hidden.get(parent) || (parent === root && folded(parent)));
    hidden.set(row.agent.id, blocked);
    family.agents.push(row.agent);
    if (!blocked || row.agent.state === 'needs-you') family.rank = Math.min(family.rank, rankOf(row.agent));
  }
  return families.sort((a, b) => (a.rank - b.rank) * (urgentFirst ? 1 : -1) || a.position - b.position).flatMap(f => f.agents);
}

/** A table reading must not move an existing target. Join only a family already contiguous in its held order. */
function heldFamilyOrder(agents: readonly AgentTileModel[], by?: GroupBy): HelperRow[] {
  const joins = joinsIn(by);
  const byId = new Map(agents.map(a => [a.id, a]));
  const path: HelperRow[] = [];
  const at = new Map<string, number>();
  const rows: HelperRow[] = [];
  for (const agent of agents) {
    const parent = agent.parentId ? byId.get(agent.parentId) : undefined;
    const position = parent && joins(agent, parent) ? at.get(parent.id) : undefined;
    const keep = position === undefined ? 0 : position + 1;
    while (path.length > keep) at.delete(path.pop()!.agent.id);
    const row = { agent, depth: position === undefined ? 0 : path[position]!.depth + 1 };
    at.set(agent.id, path.length); path.push(row); rows.push(row);
  }
  return rows;
}

/** Filtering has already run: a missing starter stays missing, including a filtered middle generation. */
export function familyGroups<G extends { agents: AgentTileModel[] }>(groups: G[], by: GroupBy): G[] {
  if (!groups.some(g => g.agents.some(a => !a.closed && a.parentId))) return groups;
  const owner = new Map<string, number>();
  const live: AgentTileModel[] = [];
  groups.forEach((g, i) => { for (const a of g.agents) { owner.set(a.id, i); if (!a.closed) live.push(a); } });
  const assigned = groups.map(g => ({ ...g, agents: [] as AgentTileModel[] }));
  let root = 0;
  for (const row of familyOrder(live, by)) {
    if (row.depth === 0) root = owner.get(row.agent.id)!;
    assigned[root]!.agents.push(row.agent);
  }
  groups.forEach((g, i) => { for (const a of g.agents) if (a.closed) assigned[i]!.agents.push(a); });
  return assigned;
}

/** Keep pinned/removed project behavior and the person's project names from the original filtered rows. */
export function projectFamilies(rows: SidebarProjects): SidebarProjects {
  const groups = familyGroups([
    ...rows.pinned.map(row => ({ agents: row.agents, row, bucket: 'pinned' as const })),
    ...rows.recent.map(row => ({ agents: row.agents, row, bucket: 'recent' as const })),
  ], 'project');
  return {
    pinned: groups.filter(g => g.bucket === 'pinned').map(g => ({ ...g.row!, agents: g.agents })),
    recent: groups.filter(g => g.bucket === 'recent').map(g => ({ ...g.row, agents: g.agents })),
    // Taking a project out of the list is the person's choice; a family never moves an agent across that boundary.
    other: rows.other,
  };
}

/** One family order for rows, cards, designs, table and tiles, after the caller's sort and leader-first order. */
export function familyRows(agents: readonly AgentTileModel[], by: GroupBy | undefined, folded: (id: string) => boolean, preserveOrder = false) {
  const order = preserveOrder ? heldFamilyOrder : familyOrder;
  const ordered = order(agents, by);
  const parents = new Map<string, string>();
  const rootIds = new Set<string>();
  const seen = new Set<string>();
  const hidden = new Map<string, boolean>();
  const counts = new Map<string, number>();
  const totals = new Map<string, number>();
  const waiting = new Map<string, number>();
  for (const { agent, depth } of ordered) {
    if (depth === 0) rootIds.add(agent.id);
    const parent = depth > 0 && agent.parentId && seen.has(agent.parentId) ? agent.parentId : undefined;
    if (parent) parents.set(agent.id, parent);
    hidden.set(agent.id, !!parent && (!!hidden.get(parent) || (rootIds.has(parent) && folded(parent))));
    seen.add(agent.id);
  }
  // Count what a family toggle can hide. A descendant that needs the person always stays visible.
  for (let i = ordered.length - 1; i >= 0; i--) {
    const a = ordered[i]!.agent;
    const parent = parents.get(a.id);
    if (parent) {
      counts.set(parent, (counts.get(parent) ?? 0) + (a.state === 'needs-you' ? 0 : 1) + (counts.get(a.id) ?? 0));
      totals.set(parent, (totals.get(parent) ?? 0) + 1 + (totals.get(a.id) ?? 0));
      waiting.set(parent, (waiting.get(parent) ?? 0) + (a.state === 'needs-you' ? 1 : 0) + (waiting.get(a.id) ?? 0));
    }
  }
  const visible = ordered.filter(({ agent }) => !hidden.get(agent.id) || agent.state === 'needs-you').map(r => r.agent);
  // A waiting child of a hidden middle generation names its own starter instead of drawing a false line.
  const bare = order(visible, by);
  const visibleParents = new Map<string, string>();
  const children = new Map<string, string[]>();
  const byId = new Map(bare.map(row => [row.agent.id, row]));
  for (const row of bare) {
    const parent = row.depth > 0 ? row.agent.parentId : undefined;
    if (!parent || !byId.has(parent)) continue;
    visibleParents.set(row.agent.id, parent);
    const siblings = children.get(parent);
    if (siblings) siblings.push(row.agent.id); else children.set(parent, [row.agent.id]);
  }
  const more = new Set<string>();
  for (const siblings of children.values()) for (let i = 0; i + 1 < siblings.length; i++) more.add(siblings[i]!);
  const lines = new Map<string, readonly number[]>();
  const items: HelperRow[] = bare.map(row => {
    const parent = visibleParents.get(row.agent.id);
    let continuations = parent ? lines.get(parent) ?? [] : [];
    if (parent && more.has(parent)) {
      const depth = Math.min(3, byId.get(parent)!.depth);
      if (!continuations.includes(depth)) continuations = [...continuations, depth];
    }
    lines.set(row.agent.id, continuations);
    return { ...row, continuations, more: more.has(row.agent.id), children: children.has(row.agent.id), total: totals.get(row.agent.id) ?? 0, waiting: waiting.get(row.agent.id) ?? 0, familyRoot: rootIds.has(row.agent.id) };
  });
  const roots = new Map<string, string>();
  let root = '';
  for (const row of items) { if (row.depth === 0) root = row.agent.id; roots.set(row.agent.id, root); }
  const keepWith = (row: HelperRow) => {
    const keep: string[] = [];
    let parent = visibleParents.get(row.agent.id);
    while (parent && keep.length < 8 && !keep.includes(parent)) {
      keep.push(parent); parent = visibleParents.get(parent);
    }
    const root = roots.get(row.agent.id);
    if (root && !keep.includes(root)) keep.push(root);
    return keep;
  };
  return { items, counts, roots, keepWith };
}
