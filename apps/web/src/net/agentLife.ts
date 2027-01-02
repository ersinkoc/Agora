import { createContext, useCallback, useSyncExternalStore } from 'react';

// t-13513: whether an agent that says it works also shows it. The ring round its logo turns while something came from it lately, and stands
// still, with "quiet for N min" in words, once nothing has for a while. Read from what the window already gets, no message of its own:
// a model answer (`agentUsageReported`), what it is doing (`AGENT_ACTIVITY`), a change of state, and processor time (`agentResources`).
// Every time here is the window's own clock at the moment the word arrived, so a machine whose clock is off is judged like any other.

/** Nothing for this long and a working agent is called quiet. Of 107,912 gaps between two lines of one agent's own log, 0.7 % were longer. */
export const QUIET_MS = 2 * 60_000;
/** A node says each running agent's processor use at least once a minute; without a word for longer than this the window knows nothing. */
export const UNHEARD_MS = 130_000;
/** Of one processor core, in thousandths: less than this is a program that only waits. Measured: a Claude Code whose tool sleeps uses 40 to
 *  90 (its own screen), a bare spinner under 10. A tool that computes uses several hundred. */
export const WAITING_CORE = 150;

/** This window's own connection is lost: it shows what it last heard, and no ring may claim that an agent works now. */
export const WindowCutOff = createContext(false);

/** A socket can be live before the first view. Once a view exists, keep showing it through reconnects. */
export const InitialConnection = createContext<'connecting' | 'offline' | undefined>(undefined);

/** What the window heard of a running agent, by its own clock. */
export interface LifeV {
  /** The last sign that it does something. */
  signMs: number;
  /** The last time its machine said its processor use, whatever the figure. */
  cpuMs?: number;
  /** Its program reports answers or what it does (some kinds never do). */
  tells?: boolean;
}

/** Whether a reading is more than a waiting program's own screen. The share is of the whole machine and a whole number of thousandths, so on a
 *  machine of many cores the least that counts is 2. With no core count any use counts: the window cannot tell, so it does not doubt. */
export const busyCpu = (permille: number, cpus: number): boolean =>
  permille >= (cpus > 0 ? Math.max(2, Math.ceil(WAITING_CORE / cpus)) : 1);

export const signed = (l: LifeV | undefined, now: number, tells = false): LifeV => ({ ...l, signMs: now, ...(tells ? { tells } : {}) });

/** A word of processor use. After a time in which none came (the machine was away, this computer slept) the count starts again: what the
 *  agent did meanwhile was not heard, so it is not silence. */
export const heardCpu = (l: LifeV | undefined, now: number, permille: number, cpus: number): LifeV =>
  ({ ...l, signMs: !l || now - (l.cpuMs ?? l.signMs) > UNHEARD_MS || busyCpu(permille, cpus) ? now : l.signMs, cpuMs: now });

/** Since when a working agent has been quiet, or nothing: it is not, or the window cannot know. It can only know of a kind that tells what it
 *  does, on a machine that says processor use now; a node away, an older one, or a window that was offline is never read as a quiet agent. */
export function quietSince(l: LifeV | undefined, now: number, working: boolean, jobsRunning = 0): number | undefined {
  if (!working || !l?.tells || l.cpuMs === undefined || jobsRunning > 0) return undefined;
  if (now - l.cpuMs > UNHEARD_MS || now - l.signMs < QUIET_MS) return undefined;
  return l.signMs;
}

// t-19505: an agent whose turn ended while programs it started still compute is no plain "Idle". Read from the same figure, by the same line
// (`busyCpu`). A node reads every 10 s and says at once what crossed that line: so a figure that stands was read again meanwhile and is
// still on its side. Two readings in turn decide either way, so the word never flickers.

/** Two rounds of a node's readings (10 s each) and the way here. */
export const BACKGROUND_MS = 25_000;
const READ_MS = 10_000;

/** The last figure this window was told live, and how long it stands; a snapshot's is not one, so a window just opened is late, never wrong. */
export interface BackgroundV {
  over: boolean;
  /** Since when this side stands, never before the turn's end; `words`: how many figures in turn said so after it. */
  since: number;
  words: number;
  restMs: number;
  heardMs: number;
  /** What the window says now. */
  on: boolean;
}

/** A figure arrived. Nothing is kept where the machine's processor count is unknown: no line, no word. */
export function heardBackground(b: BackgroundV | undefined, now: number, permille: number, cpus: number): BackgroundV | undefined {
  if (!(cpus > 0)) return undefined;
  const over = busyCpu(permille, cpus);
  const silent = !b || now - b.heardMs > UNHEARD_MS;
  const same = !silent && b.over === over;
  // The first figure after a turn still holds the turn's own work, and figures that arrive at once (a link that came back) are one.
  const counts = b && now - b.restMs >= READ_MS && now - b.heardMs >= READ_MS / 2 ? 1 : 0;
  return settledBackground({
    over, since: same ? b.since : now, words: (same ? b.words : 0) + counts,
    restMs: b?.restMs ?? now, heardMs: now, on: !silent && b.on,
  }, now);
}

/** Its turn ended, or its state changed in any way: the count starts here. */
export const restedBackground = (b: BackgroundV | undefined, now: number): BackgroundV | undefined =>
  b && { ...b, since: now, restMs: now, words: 0, on: false };

/** The same with what the passing time decided. */
export function settledBackground(b: BackgroundV, now: number): BackgroundV {
  const sure = b.words >= 2 || now - b.since >= BACKGROUND_MS;
  const on = now - b.heardMs <= UNHEARD_MS && (sure ? b.over : b.on);
  return on === b.on ? b : { ...b, on };
}

/** When time alone changes the word next, or nothing. */
export function nextBackground(b: BackgroundV): number | undefined {
  if (b.on) return b.over ? b.heardMs + UNHEARD_MS + 1 : Math.min(b.since + BACKGROUND_MS, b.heardMs + UNHEARD_MS + 1);
  return b.over && b.words < 2 && b.since + BACKGROUND_MS <= b.heardMs + UNHEARD_MS ? b.since + BACKGROUND_MS : undefined;
}

// One clock for the page: it runs only while a place that needs it is on the page and the page is in view.
const TICK_MS = 10_000;
const listeners = new Set<() => void>();
let timer: ReturnType<typeof setInterval> | undefined;
let now = 0;

const tick = () => { now = Date.now(); for (const l of [...listeners]) l(); };
function run() {
  const wanted = listeners.size > 0 && document.visibilityState !== 'hidden';
  if (wanted && timer === undefined) { tick(); timer = setInterval(tick, TICK_MS); }
  else if (!wanted && timer !== undefined) { clearInterval(timer); timer = undefined; }
}
function subscribe(l: () => void) {
  if (listeners.size === 0) document.addEventListener('visibilitychange', run);
  listeners.add(l);
  run();
  return () => {
    listeners.delete(l);
    if (listeners.size === 0) document.removeEventListener('visibilitychange', run);
    run();
  };
}
const never = () => () => {};

/** Whole minutes a working agent has been quiet (2 or more), 0 when it is not. A place draws again only when its own number changes. */
export function useQuietMinutes(a: { state: string; closed?: boolean; away?: boolean; life?: LifeV; jobs?: { running: number } }): number {
  const { life } = a, running = a.jobs?.running ?? 0;
  const working = a.state === 'working' && !a.closed && !a.away;
  const watch = working && !!life?.tells && life.cpuMs !== undefined;
  const read = useCallback(() => {
    // The time of the last tick, so two reads in one drawing agree; a sign after it is simply not quiet.
    const since = watch ? quietSince(life, now, working, running) : undefined;
    return since === undefined ? 0 : Math.floor((now - since) / 60_000);
  }, [life, watch, working, running]);
  return useSyncExternalStore(watch ? subscribe : never, read, () => 0);
}
