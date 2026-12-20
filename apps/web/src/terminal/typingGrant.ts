// t-3728 (ADR-0041 Amendment B, C): the live grant that lets this window type into an agent's terminal, as its machine lists it
// (GrantList), for the chip in the agent's pane ("You can type · 52 min", End). A grant serves every window of the owner, not only the
// one that signed it, so any live grant whose reach covers the agent counts. It mirrors the node's check (crates/agora-node/src/grants.rs
// `gate`): a command pattern covering typing (any of the typing class: `terminal.input`, `agent.prompt`, `task.dispatch`, ADR-0041
// Amendment A, and `agent.attach`, ADR-0199: an image sent to an agent is a file written for it), a scope of this agent, its project or the whole machine, and an end still ahead.
// (`projectIds.ts` imports this file's spelling fold and this file its move table: each uses the other only when called.)
import { foldProjectId as foldMovedProjectId } from '../net/projectIds';

/** What the machine says of one grant (agora.v1.GrantInfo). */
export interface ListedGrant {
  grantId?: string | null;
  scope?: string | null;
  commands?: string[] | null;
  expiresAtMs?: number | Long | null;
  /** The device whose key signed it (t-3818: only the person's own are offered again after a restart). */
  signerDeviceId?: string | null;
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
  /** The device that signed it (t-3777: Extend re-signs only a grant this person's own devices signed). */
  signer: string;
}

const TYPING_CLASS = ['terminal.input', 'agent.prompt', 'task.dispatch', 'agent.attach'];

/** The commands a grant signed with `signed` is listed with (crates/agora-node/src/grants.rs `SignedCommands::shown`, ADR-0041
 *  Amendment A): its own, then, when one of them covers typing, each member of the typing class none of them names. */
export function shownCommands(signed: readonly string[]): string[] {
  const out = [...signed];
  if (TYPING_CLASS.some((m) => signed.some((p) => matches(p, m)))) {
    for (const m of TYPING_CLASS) if (!signed.some((p) => matches(p, m))) out.push(m);
  }
  return out;
}

function matches(pattern: string, name: string): boolean {
  return pattern.endsWith('*') ? name.startsWith(pattern.slice(0, -1)) : pattern === name;
}

function ms(v: ListedGrant['expiresAtMs']): number {
  if (v == null) return 0;
  return typeof v === 'number' ? v : v.toNumber();
}

/**
 * The grant that covers typing into `agentScope`'s agent (`agent:<id>`) in `projectId` on its machine at `now`: one that this person's
 * own devices (`mine`) signed if there is one (t-3777: the owner's window also lists the grants members signed), then the one that
 * lasts longest, preferring the narrowest reach when two end together. A helper grant (`expires_at_ms` 0) never counts.
 */
export function typingGrantFor(grants: readonly ListedGrant[], agentScope: string, projectId: string | undefined, now: number,
  mine?: ReadonlySet<string>): TypingGrant | undefined {
  let best: TypingGrant | undefined;
  const rank = { agent: 0, project: 1, machine: 2 };
  const own = (g: TypingGrant) => !!mine?.has(g.signer);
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
    const next: TypingGrant = { id: g.grantId, reach, expiresAtMs, scope, commands: [...(g.commands ?? [])], signer: g.signerDeviceId ?? '' };
    if (!best || (own(next) !== own(best) ? own(next)
      : expiresAtMs > best.expiresAtMs || (expiresAtMs === best.expiresAtMs && rank[reach] < rank[best.reach]))) {
      best = next;
    }
  }
  return best;
}

/** A typing grant that reaches further than one agent, with the project it covers (t-4403). */
export interface WideTypingGrant extends TypingGrant { reach: 'project' | 'machine'; projectId?: string }

/**
 * The live typing grants of one machine that reach a whole project (`project:<id>`) or the whole machine (`node`), in the machine's
 * order (t-4403): the window's status bar shows each of these once, where every pane they cover used to repeat it in its head. A
 * helper grant (`expires_at_ms` 0) never counts.
 */
export function wideTypingGrants(grants: readonly ListedGrant[], now: number): WideTypingGrant[] {
  const out: WideTypingGrant[] = [];
  for (const g of grants) {
    const expiresAtMs = ms(g.expiresAtMs);
    if (!g.grantId || expiresAtMs <= now) continue;
    if (!(g.commands ?? []).some((p) => TYPING_CLASS.some((n) => matches(p, n)))) continue;
    const scope = g.scope ?? '';
    const base = { id: g.grantId, expiresAtMs, scope, commands: [...(g.commands ?? [])], signer: g.signerDeviceId ?? '' };
    if (scope === 'node') out.push({ ...base, reach: 'machine' });
    else if (scope.startsWith('project:') && scope.length > 'project:'.length) out.push({ ...base, reach: 'project', projectId: scope.slice('project:'.length) });
  }
  return out;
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

/** Whether two project ids name one project, as the machine compares them: the spelling folds above, and a repository that moved
 *  (ADR-0189) is its new name's project, so a grant signed under the old name still covers it. */
export function sameProject(a: string, b: string): boolean {
  return a === b || foldMovedProjectId(a) === foldMovedProjectId(b);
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

/** Grants were just given on `machine` (the restore card's Allow): a terminal whose bar holds keys there types them again. */
export function grantsGiven(machine: string): void {
  changes.dispatchEvent(new CustomEvent('given', { detail: machine }));
}

/** Calls `listener` when grants were given on `machine`; returns the unsubscribe. */
export function onGrantsGiven(machine: string, listener: () => void): () => void {
  const on = (e: Event) => { if ((e as CustomEvent<string>).detail === machine) listener(); };
  changes.addEventListener('given', on);
  return () => changes.removeEventListener('given', on);
}

// t-3818 (ADR-0041 Amendment B, C: "After a node restart, the window asks once for the grants it held, in one card"). The protocol says
// nothing of a restart, but a restart ends every grant (the node keeps them in memory only, grants.rs). So when a machine, or the
// window's link, comes back (`machineReturned`), its grants are listed again and compared with the last list read before: when none of
// the grants that were still running is there any more, they ended while the machine was away, and the typing grants among them are
// offered again. When some are still there, the others were ended by someone (an End, another window): nothing is offered.

/** Less time left than this is not worth asking about. */
export const MIN_RESTORE_MS = 60_000;

/** A typing grant that ended while its machine was away, as the restore card offers it again: the same scope, commands and end. */
export interface LostGrant {
  scope: string;
  commands: string[];
  expiresAtMs: number;
  reach: GrantReach;
  /** Who signed it: the card offers only the person's own devices' (App). */
  signer: string;
}

function reachOf(scope: string): GrantReach | undefined {
  if (scope === 'node') return 'machine';
  if (scope.startsWith('project:')) return 'project';
  if (scope.startsWith('agent:')) return 'agent';
  return undefined;
}

/** What `before` held that `after` lost, when it lost every grant still running at `now` (see above); typing grants only, the
 *  ones that `extendable` allows (signed again exactly), with at least `MIN_RESTORE_MS` left. */
export function lostOnReturn(before: readonly ListedGrant[], after: readonly ListedGrant[], now: number): LostGrant[] {
  const running = before.filter((g) => g.grantId && ms(g.expiresAtMs) > now);
  if (running.length === 0) return [];
  const still = new Set(after.map((g) => g.grantId).filter(Boolean));
  if (running.some((g) => still.has(g.grantId))) return [];
  const lost: LostGrant[] = [];
  for (const g of running) {
    const commands = [...(g.commands ?? [])];
    const reach = reachOf(g.scope ?? '');
    const expiresAtMs = ms(g.expiresAtMs);
    if (!reach || !extendable({ commands }) || expiresAtMs - now < MIN_RESTORE_MS) continue;
    lost.push({ scope: g.scope ?? '', commands, expiresAtMs, reach, signer: g.signerDeviceId ?? '' });
  }
  return lost;
}

/** Whether `lost` is still not given again in `listed` (another window, or the bar's Allow, may have given it meanwhile): no grant of
 *  the same scope and commands that lasts about as long. */
export function stillLost(lost: LostGrant, listed: readonly ListedGrant[]): boolean {
  // As signed, or as the machine lists it (the typing class spelled out, t-5452).
  const shown = shownCommands(lost.commands);
  const same = (c: readonly string[]) => (c.length === lost.commands.length && lost.commands.every((x) => c.includes(x)))
    || (c.length === shown.length && shown.every((x) => c.includes(x)));
  return !listed.some((g) => g.scope === lost.scope && same(g.commands ?? []) && ms(g.expiresAtMs) >= lost.expiresAtMs - MIN_RESTORE_MS);
}

/** The first machine whose lost grants include some that `own` devices signed and that `here` says this device signed itself, exactly
 *  so (t-5452, terminal/signedHere.ts `signedAs`), with only those, each with the commands this device signed (what the card signs
 *  again; the machine lists the typing class spelled out): the card offers no other device's grant (another person's is theirs to give
 *  again; the person's other devices offer their own), a grant without a signer is nobody's, and one the hub only lists is never
 *  signed again with one press. */
export function ownLost(entries: readonly { machine: string; lost: readonly LostGrant[] }[], own: ReadonlySet<string>,
  here: (machine: string, g: LostGrant) => readonly string[] | undefined): { machine: string; lost: LostGrant[] } | undefined {
  for (const e of entries) {
    const lost = e.lost.flatMap((g) => {
      const commands = g.signer !== '' && own.has(g.signer) ? here(e.machine, g) : undefined;
      return commands ? [{ ...g, commands: [...commands] }] : [];
    });
    if (lost.length > 0) return { machine: e.machine, lost };
  }
  return undefined;
}

const returns = new EventTarget();

/** `machine` (or, without one, every machine: the window's link) came back: its grants are compared with the last list (GrantReads),
 *  then read again by its panes. */
export function machineReturned(machine?: string): void {
  returns.dispatchEvent(new CustomEvent('returned', { detail: machine }));
  grantsChanged(machine);
}

export class GrantReads {
  private readonly cache = new Map<string, { at: number; read: Promise<readonly ListedGrant[]> }>();
  private readonly off: () => void;
  /** Each machine's last list read (t-3818), and the reads started so far. */
  private readonly last = new Map<string, readonly ListedGrant[]>();
  private seq = 0;
  /** The read each `last` came from: a read that answers after a newer one says less (agora-ac's n1: a grant ended in between would
   *  come back as held, and a restart would offer it again). */
  private readonly lastSeq = new Map<string, number>();
  /** A machine that came back: the list before it, to compare with the first list read after it (a read started later). */
  private readonly pending = new Map<string, { before: readonly ListedGrant[]; after: number }>();
  private readonly lostListeners = new Set<(machine: string, lost: LostGrant[]) => void>();

  constructor(private readonly fetch: (machine: string) => Promise<readonly ListedGrant[]>, private readonly now: () => number = Date.now) {
    const forget = (e: Event) => {
      const machine = (e as CustomEvent<string | null>).detail;
      if (machine == null) this.cache.clear(); else this.cache.delete(machine);
    };
    const returned = (e: Event) => {
      const machine = (e as CustomEvent<string | null>).detail;
      const back = machine == null ? [...this.last.keys()] : this.last.has(machine) ? [machine] : [];
      for (const m of back) {
        // The list from before the return, captured now: a read answering later must not take its place first.
        if (!this.pending.has(m)) this.pending.set(m, { before: this.last.get(m) ?? [], after: this.seq });
        this.cache.delete(m);
      }
      // After the panes had their turn to read (machineReturned tells them next), so their read is the one compared; a machine no
      // pane shows is read here.
      queueMicrotask(() => { for (const m of back) if (this.pending.has(m)) this.list(m).catch(() => undefined); });
    };
    changes.addEventListener('changed', forget);
    returns.addEventListener('returned', returned);
    this.off = () => { changes.removeEventListener('changed', forget); returns.removeEventListener('returned', returned); };
  }

  list(machine: string): Promise<readonly ListedGrant[]> {
    const hit = this.cache.get(machine);
    if (hit && this.now() - hit.at < FRESH_MS) return hit.read;
    const n = ++this.seq;
    const read = this.fetch(machine);
    this.cache.set(machine, { at: this.now(), read });
    // A failed read is not kept: the next pane asks again (and a comparison waiting for it waits for that one).
    read.then((listed) => this.listed(machine, n, listed), () => { if (this.cache.get(machine)?.read === read) this.cache.delete(machine); });
    return read;
  }

  /** Calls `listener` with the typing grants a machine lost while it was away; returns the unsubscribe. */
  onLost(listener: (machine: string, lost: LostGrant[]) => void): () => void {
    this.lostListeners.add(listener);
    return () => { this.lostListeners.delete(listener); };
  }

  private listed(machine: string, n: number, listed: readonly ListedGrant[]): void {
    if (n < (this.lastSeq.get(machine) ?? 0)) return;
    const p = this.pending.get(machine);
    if (p) {
      // A read started before the return says nothing of it.
      if (n <= p.after) return;
      this.pending.delete(machine);
      const lost = lostOnReturn(p.before, listed, this.now());
      if (lost.length > 0) for (const l of [...this.lostListeners]) l(machine, lost);
    }
    this.last.set(machine, listed);
    this.lastSeq.set(machine, n);
  }

  close(): void { this.off(); this.cache.clear(); this.pending.clear(); this.lostListeners.clear(); }
}
