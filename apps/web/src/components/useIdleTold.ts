import { useEffect, useRef } from 'react';
import { t } from '../i18n';
import type { AgentTileModel } from '../model';
import { agentTasks } from '../net/agentTasks';
import { attentionPrefs, plainName } from '../net/attention';
import { fleetPart } from '../net/fleet';
import { idleLine, type IdleEntry } from '../net/idleLine';
import { idleStep, NO_RESTS, type IdleBook } from '../net/idleTold';
import { onScreen } from '../net/onScreen';
import { readMarks } from '../net/readMarks';
import { whenToldHere } from '../net/tellOnce';
import type { BoardModel } from '../net/view';
import { taskNumberOf } from './TaskNumber';

/** At most one line, or one notification, in this long; what comes meanwhile is said together with the next. A line on screen is joined. */
export const IDLE_GAP_MS = 60_000;
/** After the link came back the window still takes in what it missed: what it sees stop in this time is taken as it is. */
export const LINK_SETTLE_MS = 3_000;
/** A timer this late means the computer slept (a browser slows a hidden window's timers to one a minute): the link may be gone without the
 *  window knowing yet, so it looks as after a lost link. */
export const SLEPT_MS = 90_000;

export interface IdleTold {
  agents: readonly AgentTileModel[];
  boards: readonly BoardModel[] | undefined;
  /** The window has the fleet as it is, now. */
  trusted: boolean;
  /** The person wants to be told when an agent finishes. */
  wanted: () => boolean;
  /** The window is shown and has the focus. */
  front: () => boolean;
  /** The app's own notification: true when it takes these (its choice is on). None outside the app. */
  app?: (ids: readonly string[]) => boolean;
  onOpen?: (id: string) => void;
  onAll?: () => void;
}

const browserNotifies = () => attentionPrefs.mode() !== 'off' && attentionPrefs.notify() !== 'off' && typeof Notification !== 'undefined' && Notification.permission === 'granted';

/** t-17930: tells once that an agent finished and stands idle, two minutes after it stopped (net/idleTold.ts): in front by the window's
 *  line, in the background by a notification where the person has them on, else by the line once they are back. Returns the look to run at
 *  each change of the fleet, with who came to rest in it; `undefined` forgets everything (the fleet is not known any more). */
export function useIdleTold(input: IdleTold): (finished: readonly string[] | undefined) => void {
  const now = useRef(input);
  now.current = input;
  const book = useRef<IdleBook>(NO_RESTS);
  const last = useRef<number | undefined>(undefined);
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const trustedAt = useRef<number | undefined>(undefined);
  // The one card an agent at work holds: what it worked on, also when it completes the card before its turn ends.
  const cards = useRef(new Map<string, string | undefined>());
  const plannedAt = useRef<number | undefined>(undefined);
  const stop = () => { if (timer.current !== undefined) clearTimeout(timer.current); timer.current = undefined; plannedAt.current = undefined; };
  const seen = (a: AgentTileModel) => (!!a.since && readMarks.seenSince(a.id, a.since)) || (now.current.front() && onScreen.get().visible.has(a.id));

  const say = (ids: readonly string[]) => {
    const l = now.current;
    const entries = ids.map((agent): IdleEntry => { const task = cards.current.get(agent); return task ? { agent, task } : { agent }; });
    if (l.front()) { idleLine.add(entries); return; }
    if (l.app?.(ids)) return;
    if (l.app || !browserNotifies()) { idleLine.add(entries); return; }
    whenToldHere(() => {
      const then = now.current;
      if (then.front()) { idleLine.add(entries); return; }
      const still = then.agents.filter((a) => ids.includes(a.id) && fleetPart(a) === 'idle' && !seen(a));
      if (still.length > 0 && browserNotifies()) notify(still, () => { window.focus(); if (still.length === 1) then.onOpen?.(still[0]!.id); else then.onAll?.(); });
    });
  };

  const look = useRef<(finished: readonly string[] | undefined) => void>(() => {});
  look.current = (finished) => {
    const l = now.current;
    if (finished === undefined) {
      stop(); book.current = NO_RESTS; cards.current.clear(); last.current = undefined; trustedAt.current = undefined; idleLine.close();
      return;
    }
    const at = Date.now();
    if (l.boards) for (const a of l.agents) {
      if (a.state !== 'working') continue;
      if (book.current.rests.has(a.id)) cards.current.delete(a.id); // a new turn
      const held = agentTasks(l.boards, a, () => false).now;
      if (held.length > 0) cards.current.set(a.id, held.length === 1 ? taskNumberOf(held[0]!.task.taskId) : undefined);
    }
    if (!l.trusted) {
      stop(); trustedAt.current = undefined;
      const rests = new Map([...book.current.rests].filter(([id]) => !finished.includes(id)));
      book.current = { ...book.current, rests };
      return;
    }
    if (plannedAt.current !== undefined && at > plannedAt.current + SLEPT_MS) trustedAt.current = undefined;
    trustedAt.current ??= at;
    const settled = trustedAt.current + LINK_SETTLE_MS;
    if (!l.wanted()) book.current = { ...book.current, rests: new Map() };
    // While its line is on screen the next one joins it; else one line, or notification, a minute.
    const gap = last.current === undefined || (l.front() && idleLine.get().length > 0) ? at : last.current + IDLE_GAP_MS;
    const r = idleStep(book.current, l.agents, at < settled ? [] : finished, at, seen, Math.max(gap, settled));
    book.current = r.book;
    if (r.tell.length > 0) { last.current = at; say(r.tell); }
    for (const id of [...cards.current.keys()]) if (!book.current.rests.has(id) && !l.agents.some((a) => a.id === id && a.state === 'working')) cards.current.delete(id);
    stop();
    if (r.nextAt !== undefined) { plannedAt.current = r.nextAt; timer.current = setTimeout(() => look.current([]), Math.max(0, r.nextAt - at)); }
  };
  // Looking at an agent, in this window or another of the person's, is as good as being told.
  useEffect(() => {
    const again = () => { if (book.current.rests.size > 0) look.current([]); };
    const off = [onScreen.subscribe(again), readMarks.subscribe(again)];
    window.addEventListener('focus', again);
    return () => { for (const o of off) o(); window.removeEventListener('focus', again); };
  }, []);
  useEffect(() => () => look.current(undefined), []);
  return look.current;
}

// Its own tag: it never takes the place of the one that says an agent needs the person. Names only when the person asked for them.
function notify(agents: readonly AgentTileModel[], onClick: () => void): void {
  const named = attentionPrefs.notify() === 'named' && agents.length === 1;
  const name = named ? plainName(agents[0]!.name) : undefined, machine = named ? plainName(agents[0]!.machine) : undefined;
  try {
    const n = new Notification(t('notify-idle-title'), {
      body: name ? t(machine ? 'notify-idle-body-named-on' : 'notify-idle-body-named', { name, machine: machine ?? '' }) : t('notify-idle-body', { count: agents.length }),
      tag: 'agora-idle',
    });
    n.onclick = () => { try { n.close(); } catch { /* already gone */ } onClick(); };
  } catch { /* not allowed here */ }
}
