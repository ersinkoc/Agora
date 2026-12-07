// t-3728 (ADR-0041 Amendment B, C): the live grant that lets this window type into an agent's terminal, as its machine lists it
// (GrantList), for the chip in the agent's pane ("You can type · 52 min", End). A grant serves every window of the owner, not only the
// one that signed it, so any live grant whose reach covers the agent counts. It mirrors the node's check (crates/agora-node/src/grants.rs
// `gate`): a command pattern covering typing (any of the typing class: `terminal.input`, `agent.prompt`, `task.dispatch`, ADR-0041
// Amendment A), a scope of this agent, its project or the whole machine, and an end still ahead.

/** What the machine says of one grant (agora.v1.GrantInfo). */
export interface ListedGrant {
  grantId?: string | null;
  scope?: string | null;
  commands?: string[] | null;
  expiresAtMs?: number | Long | null;
}
interface Long { toNumber(): number }

export type GrantReach = 'agent' | 'project' | 'machine';

export interface TypingGrant {
  id: string;
  reach: GrantReach;
  expiresAtMs: number;
  /** As the machine lists them: what Extend signs again (`extendable`). */
  scope: string;
  commands: string[];
}

const TYPING_CLASS = ['terminal.input', 'agent.prompt', 'task.dispatch'];

function matches(pattern: string, name: string): boolean {
  return pattern.endsWith('*') ? name.startsWith(pattern.slice(0, -1)) : pattern === name;
}

function ms(v: ListedGrant['expiresAtMs']): number {
  if (v == null) return 0;
  return typeof v === 'number' ? v : v.toNumber();
}

/**
 * The grant that covers typing into `agentScope`'s agent (`agent:<id>`) in `projectId` on its machine at `now`: the one that lasts
 * longest, preferring the narrowest reach when two end together. A helper grant (`expires_at_ms` 0) never counts.
 */
export function typingGrantFor(grants: readonly ListedGrant[], agentScope: string, projectId: string | undefined, now: number): TypingGrant | undefined {
  let best: TypingGrant | undefined;
  const rank = { agent: 0, project: 1, machine: 2 };
  for (const g of grants) {
    const expiresAtMs = ms(g.expiresAtMs);
    if (!g.grantId || expiresAtMs <= now) continue;
    if (!(g.commands ?? []).some((p) => TYPING_CLASS.some((n) => matches(p, n)))) continue;
    const scope = g.scope ?? '';
    let reach: GrantReach | undefined;
    if (scope === agentScope) reach = 'agent';
    else if (scope === 'node') reach = 'machine';
    else if (projectId && scope.startsWith('project:') && sameProject(scope.slice('project:'.length), projectId)) reach = 'project';
    if (!reach) continue;
    if (!best || expiresAtMs > best.expiresAtMs || (expiresAtMs === best.expiresAtMs && rank[reach] < rank[best.reach])) {
      best = { id: g.grantId, reach, expiresAtMs, scope, commands: [...(g.commands ?? [])] };
    }
  }
  return best;
}

// ADR-0115: a project id on a host that ignores case (crates/agora-core/src/project.rs `CASE_INSENSITIVE_HOSTS`) may be signed in
// another case, or with a `.git` the machine drops; the machine folds those before it compares (`fold_project_id`), and any other id
// is compared as it is.
const CASE_INSENSITIVE_HOSTS = ['github.com', 'gitlab.com', 'bitbucket.org', 'codeberg.org'];

export function foldProjectId(id: string): string {
  const hash = id.lastIndexOf('#');
  if (hash < 0) return id;
  const remote = id.slice(0, hash);
  const slash = remote.indexOf('/');
  if (slash < 0) return id;
  const host = remote.slice(0, slash);
  if (!CASE_INSENSITIVE_HOSTS.includes(host)) return id;
  // ASCII only, as the machine's `to_ascii_lowercase`: another letter keeps its case there, so it keeps it here.
  let path = remote.slice(slash + 1).replace(/[A-Z]/g, (c) => c.toLowerCase());
  if (path.endsWith('.git')) path = path.slice(0, -4);
  return `${host}/${path}${id.slice(hash)}`;
}

function sameProject(a: string, b: string): boolean {
  return a === b || foldProjectId(a) === foldProjectId(b);
}

/** Whether Extend may sign `grant` again as it is: only a grant of typing alone (every command one of the typing class, by name), so
 *  the new grant is exactly the one the chip's words describe ("You can type"), never a wider one made elsewhere (a `*` pattern, or
 *  typing with other commands, which the chip does not name). */
export function extendable(grant: Pick<TypingGrant, 'commands'>): boolean {
  return grant.commands.length > 0 && grant.commands.every((c) => TYPING_CLASS.includes(c));
}

/** The chip offers Extend from this long before the end (ADR-0041 Amendment B, C: "shortly before a live grant ends"). */
export const EXTEND_BEFORE_MS = 5 * 60_000;

/** Whole minutes left, rounded up, so the chip never says 0 while the grant still holds. */
export function minutesLeft(expiresAtMs: number, now: number): number {
  return Math.max(0, Math.ceil((expiresAtMs - now) / 60_000));
}

// One read of a machine's grants serves every pane on it: reads within `FRESH_MS` share one answer, and a change (an OK given, a grant
// ended, a new question) drops it so the next read asks the machine again.
const FRESH_MS = 15_000;
const changes = new EventTarget();

/** The grants of `machine` changed (an OK was given or a grant ended here, or the machine asked again): panes read them again.
 *  Without a machine, every machine's: the window linked to its hub again, and a grant may have ended meanwhile. */
export function grantsChanged(machine?: string): void {
  changes.dispatchEvent(new CustomEvent('changed', { detail: machine }));
}

/** Calls `listener` when the grants of `machine` change (or every machine's); returns the unsubscribe. */
export function onGrantsChanged(machine: string, listener: () => void): () => void {
  // A CustomEvent's absent detail reads as null: every machine.
  const on = (e: Event) => { const d = (e as CustomEvent<string | null>).detail; if (d == null || d === machine) listener(); };
  changes.addEventListener('changed', on);
  return () => changes.removeEventListener('changed', on);
}

export class GrantReads {
  private readonly cache = new Map<string, { at: number; read: Promise<readonly ListedGrant[]> }>();
  private readonly off: () => void;

  constructor(private readonly fetch: (machine: string) => Promise<readonly ListedGrant[]>, private readonly now: () => number = Date.now) {
    const forget = (e: Event) => {
      const machine = (e as CustomEvent<string | null>).detail;
      if (machine == null) this.cache.clear(); else this.cache.delete(machine);
    };
    changes.addEventListener('changed', forget);
    this.off = () => changes.removeEventListener('changed', forget);
  }

  list(machine: string): Promise<readonly ListedGrant[]> {
    const hit = this.cache.get(machine);
    if (hit && this.now() - hit.at < FRESH_MS) return hit.read;
    const read = this.fetch(machine);
    this.cache.set(machine, { at: this.now(), read });
    // A failed read is not kept: the next pane asks again.
    read.catch(() => { if (this.cache.get(machine)?.read === read) this.cache.delete(machine); });
    return read;
  }

  close(): void { this.off(); this.cache.clear(); }
}
