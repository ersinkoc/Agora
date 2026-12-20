import { t } from '../i18n';
import { visible } from './hidden';
import { agoWords } from './time';
import { bytesLabel, num, type MachineFigures } from './view';

// ADR-0197 section 1 (t-11669 step 1): what each running agent uses on its machine, as its node reported it (`AgentResources`, the hub's
// `AgentSnapshot.resources`), and the words for it. No screen here: the figures, the wording and the machine table's sums, so the places that
// show them say the same thing. Absent is absent: a node that does not measure (an older one, or no reader on its system) sends nothing, and an
// ended agent has none.

/** A child process an agent has run longest: its program's name only, never its arguments. `ageS` is 0 until a node can read it. */
export interface ChildUse { name: string; ageS: number; cpuPermille: number }
export interface AgentResourcesV {
  /** The agent's share of the whole machine's processor time since the previous reading, 0..1000. */
  cpuPermille: number;
  memoryBytes: number;
  /** The most memory it has used since it started (never below the current figure). */
  memoryPeakBytes: number;
  processes: number;
  /** Processes left running after the agent's own process ended (a server it started), 0 when none. */
  outliving: number;
  children: ChildUse[];
  /** When the node read these figures, ms since the epoch. */
  atMs: number;
  /** The CPU shares (permille) of the last readings the window saw, oldest first, at most `HISTORY_MAX`: the strip of a rich card and of the breakdown. Kept in memory with the agent, gone with it. */
  history?: readonly number[];
}

type Wire = {
  cpuPermille?: number | null; memoryBytes?: unknown; memoryPeakBytes?: unknown; processes?: number | null; outliving?: number | null;
  children?: { name?: string | null; ageS?: unknown; cpuPermille?: number | null }[] | null; atMs?: unknown;
};

/** How many children a reading holds and how long a program name is kept (the hub keeps the same bounds). */
export const CHILDREN_MAX = 3;
export const CHILD_NAME_MAX = 64;
/** A reading older than this is stale: drawn in italics, with its age in words. The node says each running agent at least once a minute
 *  (2bd0d4c45); two minutes leave room for a node whose clock is a little behind the window's (both compare `at_ms` with the window's own time). */
export const STALE_MS = 120_000;

/** How many readings of CPU the window keeps of an agent. */
export const HISTORY_MAX = 30;

/** `next` with the CPU history of `prev` and its own point added, once per reading (a reading seen again, or an older one, adds none). */
export function withHistory(next: AgentResourcesV | undefined, prev: AgentResourcesV | undefined): AgentResourcesV | undefined {
  if (!next) return undefined;
  const before = prev?.history ?? (prev ? [prev.cpuPermille] : []);
  const fresh = !prev || next.atMs > prev.atMs;
  return { ...next, history: (fresh ? [...before, next.cpuPermille] : before).slice(-HISTORY_MAX) };
}

/** A reading from the wire, or nothing when there is none (`null`/`undefined`) or it holds no process: a figure of nothing is not a figure. */
export function resourcesOf(w: Wire | null | undefined): AgentResourcesV | undefined {
  if (!w) return undefined;
  const processes = Math.max(0, Math.trunc(w.processes ?? 0));
  const memoryBytes = Math.max(0, num(w.memoryBytes as never));
  if (processes === 0 && memoryBytes === 0) return undefined;
  return {
    cpuPermille: Math.min(1000, Math.max(0, Math.trunc(w.cpuPermille ?? 0))),
    memoryBytes,
    memoryPeakBytes: Math.max(memoryBytes, num(w.memoryPeakBytes as never)),
    processes,
    outliving: Math.min(processes, Math.max(0, Math.trunc(w.outliving ?? 0))),
    children: (w.children ?? []).slice(0, CHILDREN_MAX).flatMap((c) => {
      // A name is untrusted text (an agent names its own programs): it is read as text, cut by characters, never by bytes.
      const name = visible(c.name ?? '');
      return name ? [{ name: [...name].slice(0, CHILD_NAME_MAX).join(''), ageS: Math.max(0, num(c.ageS as never)), cpuPermille: Math.min(1000, Math.max(0, Math.trunc(c.cpuPermille ?? 0))) }] : [];
    }),
    atMs: num(w.atMs as never),
  };
}

/** Whether a reading is old (its node stopped saying it, or the machine is away): the figure stays, muted. */
export const staleResources = (r: AgentResourcesV, now: number) => r.atMs > 0 && now - r.atMs > STALE_MS;

/** "12%", "<1%" for a share above 0 and below 1 %, "0%" only for an agent that used nothing. */
export function cpuWords(permille: number): string {
  if (!(permille > 0)) return t('agent-use-cpu-percent', { percent: 0 });
  if (permille < 10) return t('agent-use-cpu-under-one');
  return t('agent-use-cpu-percent', { percent: Math.round(permille / 10) });
}

/** The memory as the window says memory everywhere ("1.2 GB"); nothing below one byte. */
export const memoryWords = (bytes: number) => bytesLabel(bytes);

/** The one figure: "12% CPU · 1.2 GB". The same words in the Agents list, the pane head and the breakdown. */
export const figureWords = (r: AgentResourcesV) => t('agent-use-figure', { value: cpuWords(r.cpuPermille), size: memoryWords(r.memoryBytes) || '0 B' });

/** The figure where a line is short (an agent's line in the Agents list, t-11669 step 4): "12% · 1.2 GB"; its title says what each is. */
export const figureShortWords = (r: AgentResourcesV) => t('agent-use-figure-short', { value: cpuWords(r.cpuPermille), size: memoryWords(r.memoryBytes) || '0 B' });

/** The figure's title, the same wherever it is shown: what each figure is of, the share in CPUs when the machine's count is known, and, for
 *  a reading older than STALE_MS, when it was read. */
export function figureTitle(r: AgentResourcesV, cpuCount: number, now: number): string {
  const stale = staleResources(r, now);
  return [t('agent-use-figure-title', { value: cpuWords(r.cpuPermille), size: memoryWords(r.memoryBytes) || '0 B' }), cpusWords(r.cpuPermille, cpuCount),
    stale && r.atMs > 0 ? t('agent-use-read', { time: agoWords(r.atMs, now) }) : undefined].filter(Boolean).join(' · ');
}

/** The share in CPUs, for a tooltip: 190 permille of 10 CPUs is "1.9 CPUs". Nothing when the machine's CPU count is unknown. */
export function cpusWords(permille: number, cpuCount: number): string | undefined {
  if (!(cpuCount > 0) || !(permille > 0)) return undefined;
  const cpus = (permille / 1000) * cpuCount;
  return t('agent-use-cpus', { count: cpus < 0.1 ? '<0.1' : Math.round(cpus * 10) / 10 });
}

export type TableSort = 'cpu' | 'memory' | 'name';
export interface TableRow { id: string; name: string; resources: AgentResourcesV }
export interface MachineTable {
  rows: TableRow[];
  /** What these agents use together. */
  total: { cpuPermille: number; memoryBytes: number; processes: number; outliving: number };
  /** The machine's own figures minus the agents' sum, never below 0: what is not these agents'. Absent when the machine reports none. */
  rest?: { cpuPermille: number; memoryBytes: number };
}

/** The per-agent table of one machine: the agents that have a reading, sorted (CPU, memory: most first, name: A to Z), ties by name then id
 *  so rows do not jump between readings; the totals, and the rest of the machine from its own figures. */
export function machineTable(agents: readonly TableRow[], figures: MachineFigures | undefined, sort: TableSort = 'cpu'): MachineTable {
  const key = (r: TableRow) => (sort === 'memory' ? r.resources.memoryBytes : r.resources.cpuPermille);
  const rows = [...agents].sort((a, b) => (sort === 'name' ? 0 : key(b) - key(a)) || a.name.localeCompare(b.name) || (a.id < b.id ? -1 : a.id > b.id ? 1 : 0));
  const total = rows.reduce((s, r) => ({ cpuPermille: s.cpuPermille + r.resources.cpuPermille, memoryBytes: s.memoryBytes + r.resources.memoryBytes, processes: s.processes + r.resources.processes, outliving: s.outliving + r.resources.outliving }), { cpuPermille: 0, memoryBytes: 0, processes: 0, outliving: 0 });
  const rest = figures && (figures.cpuCount > 0 || figures.memTotal > 0)
    ? { cpuPermille: Math.max(0, figures.cpuBusy - total.cpuPermille), memoryBytes: Math.max(0, figures.memTotal - figures.memAvailable - total.memoryBytes) }
    : undefined;
  return { rows, total, ...(rest ? { rest } : {}) };
}
