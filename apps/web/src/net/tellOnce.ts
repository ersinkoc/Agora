// t-13718: one computer tells once. Every window of this browser decided alone whether to sound and notify, so a window in the background
// told the person while they looked at another window of the same Agora, and two windows in the background both sounded. Now, with the
// browser's own Web Locks (one origin, no hub, no timers that a browser slows in the background):
// - a window in front holds the shared lock `agora-front:<scope>` and gives it back when it is hidden or loses the focus; a closed or
//   crashed window gives its locks back by itself;
// - one window holds the exclusive lock `agora-tell:<scope>`; when it closes, the next window that waits gets it;
// - a window in the background tells (a sound, a notification, the desktop app's notification) only when no window of the same scope is in
//   front and it holds `agora-tell`. A window in front does as it did before.
// A window holds these locks only while it can tell: its link is live and it is not in safe mode (`setTellActive`). One that lost its
// link, or runs in safe mode, gives them back, so a live window beside it tells.
// Nothing is lost by order: a window that was told "not you" keeps what it did not tell, and looks again when it gets the tell lock, and
// the holder of the tell lock that was told "a window is in front" looks again as soon as no window is in front any more (it queues one
// exclusive request on `agora-front`, granted only then, and gives it back at once). Each window marks a request as told only when it
// told it itself. When the telling passes to the next window (the one that told was closed), that window shows once more what still
// waits; it has the same tag, so it replaces the last notification.
// Going from one Agora window to another, the first loses the focus some milliseconds before the second has it. So the answer settles
// first: the look-again comes SETTLE_MS after no window was in front, and a window that left the front less than SETTLE_MS ago waits the
// rest of that time before it asks; by then the window the person went to holds the front lock.
// The scope is the hub and the person signed in, so the windows of two people, or of two hubs, never silence each other. Without Web
// Locks (plain http on the network, an older browser) every window tells, at once, as before; and when in doubt a window tells: a query
// that fails or has no answer within a second counts as "tell". Two browsers on one computer cannot be joined this way; each tells.

/** The part of the browser's LockManager used here (navigator.locks). */
export interface Locks {
  request(name: string, options: { mode: 'shared' | 'exclusive' }, callback: () => Promise<unknown>): Promise<unknown>;
  query(): Promise<{ held?: readonly { name?: string; mode?: string }[] }>;
}

/** How long a window waits for the locks' answer before it tells anyway. */
export const ASK_WITHIN_MS = 1000;
/** How long the windows have to hand the front over, from one Agora window to another, before a look-again or an ask is answered. */
export const SETTLE_MS = 500;

export interface Teller {
  /** Whether this window has locks to ask at all; without them it tells, at once, as before. */
  readonly asks: boolean;
  /** This window is in front, or no longer is. */
  front(inFront: boolean): void;
  /** This window can tell (live link, not safe mode), or no longer can: it holds its locks only while it can. */
  active(on: boolean): void;
  /** Whether this window, in the background, is the one to tell now. */
  mayTell(): Promise<boolean>;
  /** Gives back every lock (another scope, or the window's session ended). */
  stop(): void;
}

export const tellScope = (hub: string, person: string): string => `${hub}|${person}`;

/** `chance`: called when this window may now be the one to tell where it was not (it got the tell lock, or no window is in front). */
export function teller(scope: string, locks: Locks | undefined, chance: () => void = () => {}, askWithinMs = ASK_WITHIN_MS): Teller {
  const frontName = `agora-front:${scope}`;
  const tellName = `agora-tell:${scope}`;
  let stopped = false;
  let on = true;
  let inFront = false;
  // The tell lock: asked for, held (`tells`), and the way to give it back.
  let tellAsked = false;
  let tells = false;
  let endTell: (() => void) | undefined;
  // This window's own hold on the front lock: from its grant until the lock is back (the release itself is not at once).
  let holdsFront = false;
  let endFront: (() => void) | undefined;
  let watching = false;
  let leftFront = -Infinity;
  // `after(refused)`: once the lock is back, or the request was refused.
  const ask = (name: string, mode: 'shared' | 'exclusive', held: () => Promise<unknown>, after: (refused: boolean) => void = () => {}) => {
    try {
      void locks!.request(name, { mode }, held).then(() => after(false), () => after(true));
      return true;
    } catch { return false; }
  };
  const holdTell = () => {
    if (!locks || stopped || !on || tellAsked) return;
    tellAsked = true;
    const asked = ask(tellName, 'exclusive', () => {
      if (stopped || !on) return Promise.resolve();
      tells = true;
      chance();
      return new Promise<void>((done) => { endTell = done; });
    }, (refused) => {
      tells = false; tellAsked = false; endTell = undefined;
      // Turned off and on again before the lock was back: ask again (holdTell checks stopped and on itself); not after a refusal.
      if (!refused) holdTell();
    });
    if (!asked) tellAsked = false;
  };
  const giveTell = () => { endTell?.(); endTell = undefined; };
  const holdFront = () => {
    if (!locks || stopped || !on || !inFront || endFront) return;
    let release: () => void = () => {};
    const held = new Promise<void>((done) => { release = done; });
    endFront = release;
    if (!ask(frontName, 'shared', () => { holdsFront = true; return held; }, () => { holdsFront = false; })) endFront = undefined;
  };
  const giveFront = () => { if (endFront) leftFront = performance.now(); endFront?.(); endFront = undefined; };
  // Once no window is in front: look again (granted only when no window holds `agora-front`, given back at once).
  const watchFront = () => {
    if (!locks || stopped || watching) return;
    watching = true;
    if (!ask(frontName, 'exclusive', () => {
      // Given back at once; the look-again comes once the front had time to pass to another window.
      setTimeout(() => { if (!stopped) chance(); }, SETTLE_MS);
      return Promise.resolve();
    }, () => { watching = false; })) watching = false;
  };
  holdTell();
  return {
    asks: !!locks,
    front(now) {
      inFront = now;
      if (now) holdFront(); else giveFront();
    },
    active(now) {
      if (now === on) return;
      on = now;
      if (on) { holdTell(); holdFront(); } else { giveTell(); giveFront(); }
    },
    async mayTell() {
      if (!locks || stopped) return true;
      const since = performance.now() - leftFront;
      if (since < SETTLE_MS) await new Promise((done) => { setTimeout(done, SETTLE_MS - since); });
      try {
        const answer = await Promise.race([
          locks.query(),
          new Promise<undefined>((done) => { setTimeout(() => done(undefined), askWithinMs); }),
        ]);
        if (!answer) return true;
        const held = answer.held ?? [];
        // Windows in front hold the front lock shared; an exclusive hold on it is a window's look-again, not a window in front.
        const fronts = held.filter((l) => l.name === frontName && l.mode !== 'exclusive').length - (holdsFront ? 1 : 0);
        if (fronts > 0) {
          if (tells) watchFront();
          return false;
        }
        // Nobody holds the tell lock (it is being passed on, or every window gave it back): tell rather than stay silent.
        return tells || !held.some((l) => l.name === tellName);
      } catch {
        return true;
      }
    },
    stop() {
      stopped = true;
      giveTell();
      giveFront();
    },
  };
}

// ---- This window's one teller ---------------------------------------------------------------------------------------------------------

let current: { scope: string; teller: Teller } | undefined;
let watching = false;
let activeNow = true;
let chances = 0;
const chanceListeners = new Set<() => void>();
const browserLocks = (): Locks | undefined => {
  try { return (globalThis.navigator as Navigator & { locks?: Locks } | undefined)?.locks; } catch { return undefined; }
};
const inFrontNow = (): boolean => {
  try { return document.visibilityState === 'visible' && document.hasFocus(); } catch { return false; }
};
const look = () => { current?.teller.front(inFrontNow()); };
const chance = () => { chances++; for (const l of [...chanceListeners]) l(); };

/** Sets this window's scope (App, once the hub has said who is signed in); undefined when it has none. */
export function setTellScope(scope: string | undefined, locks: Locks | undefined = browserLocks()): void {
  if (current?.scope === scope) return;
  current?.teller.stop();
  current = scope ? { scope, teller: teller(scope, locks, chance) } : undefined;
  current?.teller.active(activeNow);
  if (current && !watching && typeof window !== 'undefined') {
    watching = true;
    window.addEventListener('focus', look);
    window.addEventListener('blur', look);
    document.addEventListener('visibilitychange', look);
  }
  look();
}

/** Whether this window can tell at all now: its link is live and it is not in safe mode (App). */
export function setTellActive(on: boolean): void {
  activeNow = on;
  current?.teller.active(on);
}

/** Runs `tell` when this window is the one to tell: at once where nothing is to be asked (no scope, no locks: as before), else once the
 *  locks have answered yes. */
export function whenToldHere(tell: () => void): void {
  if (!current || !current.teller.asks) { tell(); return; }
  void current.teller.mayTell().then((ok) => { if (ok) tell(); });
}

/** A count that goes up whenever this window may now be the one to tell where it was not: what it did not tell, it looks at again. */
export const tellChances = {
  get: (): number => chances,
  subscribe(l: () => void) { chanceListeners.add(l); return () => { chanceListeners.delete(l); }; },
};
