import { useEffect, useRef, useState, useSyncExternalStore } from 'react';
import { t } from '../i18n';
import type { AgentTileModel } from '../model';
import { whoOf } from '../net/attention';
import { desktopNotifyPrefs, flush as flushApp, gate as gateApp, notifiable, sendToApp, shellEvents, type ShellEvent } from '../net/desktopNotify';
import type { NoticeItem } from '../net/fleet';
import { changes, finishedMarks, type Seen } from '../net/finished';
import { readMarks } from '../net/readMarks';
import { onScreen } from '../net/onScreen';
import { audible, flush, gate, inFront, openGate, soundPrefs, type Gate, type SoundEvent, type SoundKind, type SoundPresence, type SoundVolume } from '../net/sounds';
import { SAFE } from '../plugins/safe';
import { whenToldHere } from '../net/tellOnce';
import { tellsWhen } from '../net/tellWhen';
import type { BoardModel } from '../net/view';
import { playSound, unlockSounds } from './chime';
import { useAppNotify } from './useAppNotify';
import { useIdleTold } from './useIdleTold';

// Whether the window is shown and has the focus, read when it matters and again on every change of either.
export interface PagePresence { visible: boolean; focused: boolean }
const readPage = (): PagePresence => ({ visible: document.visibilityState === 'visible', focused: document.hasFocus() });
function usePagePresence(read: () => PagePresence): PagePresence {
  const [, bump] = useState(0);
  useEffect(() => {
    const on = () => bump((n) => n + 1);
    window.addEventListener('focus', on);
    window.addEventListener('blur', on);
    document.addEventListener('visibilitychange', on);
    return () => { window.removeEventListener('focus', on); window.removeEventListener('blur', on); document.removeEventListener('visibilitychange', on); };
  }, []);
  return read();
}

// What changed in the fleet, heard by the person: a sound when an agent finishes or needs you (net/sounds.ts has the rules), inside the
// desktop app a notification of the app's own for the same events when the person turned them on (net/desktopNotify.ts; that an agent
// finished is told there, and by the window's one line, once it has stood idle for two minutes: useIdleTold.ts), and the
// "finished" mark on an agent that finished while they were not looking at it (net/finished.ts). Draws nothing: the marks are drawn by the
// tiles, rows and tabs, and every sound has its sign on screen too (the state, the Needs you list, the mark), so a sound is never the only
// one. `ready`: the window has the fleet as it is (a hub window before its first snapshot, or after it signed out, has not), so the first
// look after it is taken as it is, with no sound and no mark.
export function AgentAlerts({ agents, attention, ready, trusted = true, boards, onOpen, onAll, safe = SAFE, page = readPage, play = playSound, inApp, notify = sendToApp }: {
  agents: readonly AgentTileModel[];
  attention: readonly NoticeItem[];
  ready: boolean;
  // The link is live and the window is not behind: what it sees stop, stopped now.
  trusted?: boolean;
  // For the card an agent worked on, and where a notification's click goes: to the one agent, or to where several are seen.
  boards?: readonly BoardModel[];
  onOpen?: (id: string) => void;
  onAll?: () => void;
  safe?: boolean;
  page?: () => PagePresence;
  play?: (kind: SoundKind, volume: SoundVolume) => void;
  // Inside a desktop app that has its own notifications (asked of it once by default), and how one is asked for (tests replace both).
  inApp?: boolean;
  notify?: (events: ShellEvent[]) => void;
}) {
  const screen = useSyncExternalStore(onScreen.subscribe, onScreen.get, onScreen.get);
  const hasApp = useAppNotify();
  const app = inApp ?? hasApp;
  const presence = usePagePresence(page);
  const front = presence.visible && presence.focused;

  // The latest of everything a timer reads, so a sound that waited is checked against the window as it is when it plays.
  const seen = useRef<Seen | undefined>(undefined);
  const latest = useRef({ page, safe, play, inApp: app, notify, agents, attention });
  latest.current = { page, safe, play, inApp: app, notify, agents, attention };
  const where = (): SoundPresence => ({ ...latest.current.page(), viewing: onScreen.get().focused });
  const stillAudible = (ev: SoundEvent): boolean => {
    if (!audible(ev, soundPrefs.get(), soundPrefs.muted(), where(), latest.current.safe)) return false;
    // A sound that waited says something still true: the agent still asks, or is still finished, and the window still knows it (a
    // fleet that went away with the connection says nothing any more, #1232).
    if (ev.agent !== undefined && !latest.current.agents.some((x) => x.id === ev.agent)) return false;
    const s = seen.current;
    if (!s || ev.agent === undefined) return true;
    return ev.kind === 'needs-you' ? s.asking.has(ev.agent) : s.states.get(ev.agent) === 'idle' || s.states.get(ev.agent) === 'finished';
  };

  // The marks of agents the person looked at in another window since they came to rest.
  const readElsewhere = () => {
    const read = latest.current.agents.filter((a) => finishedMarks.has(a.id) && !!a.since && readMarks.seenSince(a.id, a.since)).map((a) => a.id);
    if (read.length > 0) finishedMarks.apply({ seen: new Set(read) });
  };

  const gateRef = useRef<Gate>(openGate());
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const run = (r: { play?: SoundEvent; waitMs?: number; next: Gate }) => {
    gateRef.current = r.next;
    if (r.play) {
      // t-13718: in front as before; in the background only this computer's one window plays (net/tellOnce.ts).
      const ev = r.play;
      if (inFront(where())) latest.current.play(ev.kind, soundPrefs.get().volume);
      // After the locks' answer: only if it still applies (the request may have been answered meanwhile).
      else whenToldHere(() => { if (stillAudible(ev)) latest.current.play(ev.kind, soundPrefs.get().volume); });
    }
    if (r.waitMs !== undefined && timer.current === undefined) {
      timer.current = setTimeout(() => { timer.current = undefined; run(flush(gateRef.current, Date.now(), stillAudible)); }, r.waitMs);
    }
  };
  // The app's notifications: the same events, their own rules and their own gap (net/desktopNotify.ts).
  const stillNotifiable = (ev: SoundEvent): boolean => {
    const l = latest.current;
    if (!l.inApp || !notifiable(ev, desktopNotifyPrefs.get(), where(), l.safe)) return false;
    const s = seen.current;
    if (!s || ev.agent === undefined) return true;
    return ev.kind === 'needs-you' ? s.asking.has(ev.agent) : s.states.get(ev.agent) === 'idle' || s.states.get(ev.agent) === 'finished';
  };
  // The name shown is the agent's, from the list or from the request that asks (an agent the list does not have yet).
  const nameOf = (id: string): string | undefined => {
    const l = latest.current;
    const a = l.agents.find((x) => x.id === id);
    if (a) return a.name;
    const it = l.attention.find((x) => (x.kind === 'approval' ? x.approval.agentId === id : x.kind === 'flow' && x.key === id));
    if (it?.kind === 'flow') return t('flow-line-name', { name: it.end.name });
    return it ? whoOf(it).name : undefined;
  };
  const appGate = useRef<Gate>(openGate());
  const appTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const runApp = (r: { send?: SoundEvent[]; waitMs?: number; next: Gate }) => {
    appGate.current = r.next;
    if (r.send && r.send.length > 0) {
      const sent = r.send;
      // t-13718: the app's notifications come from the background, by this computer's one window; after the locks' answer, only what
      // still applies.
      whenToldHere(() => { const evs = shellEvents(sent.filter(stillNotifiable), nameOf); if (evs.length > 0) latest.current.notify(evs); });
    }
    if (r.waitMs !== undefined && appTimer.current === undefined) {
      appTimer.current = setTimeout(() => { appTimer.current = undefined; runApp(flushApp(appGate.current, Date.now(), stillNotifiable)); }, r.waitMs);
    }
  };

  const idle = useIdleTold({ agents, boards, trusted, onOpen, onAll,
    wanted: () => tellsWhen(soundPrefs.get(), app ? desktopNotifyPrefs.get() : undefined, 'finished'),
    front: () => { const p = latest.current.page(); return p.visible && p.focused; },
    ...(app ? { app: (ids: readonly string[]) => {
      const evs = ids.map((id): SoundEvent => ({ kind: 'finished', agent: id })).filter(stillNotifiable);
      if (evs.length > 0) runApp(gateApp(appGate.current, evs, Date.now()));
      return evs.length > 0;
    } } : {}) });

  // Gone (signed out: the sign-in page is drawn instead): no sound or notification waits, and what was marked belongs to that session.
  useEffect(() => () => {
    if (timer.current !== undefined) clearTimeout(timer.current);
    if (appTimer.current !== undefined) clearTimeout(appTimer.current);
    finishedMarks.set([]);
  }, []);

  // The audio may start only on an act of the person's: their first click or key in this visit starts it, when sounds are on.
  useEffect(() => {
    if (safe) return;
    const on = () => { if (soundPrefs.get().on) unlockSounds(); };
    window.addEventListener('pointerdown', on, true);
    window.addEventListener('keydown', on, true);
    return () => { window.removeEventListener('pointerdown', on, true); window.removeEventListener('keydown', on, true); };
  }, [safe]);

  useEffect(() => {
    // Not knowing the fleet (signed out, another hub): what was marked belongs to the last look, and the next look starts afresh.
    if (!ready) {
      if (seen.current) finishedMarks.set([]);
      seen.current = undefined;
      // What waited belongs to the last look: never play or send it after the fleet is no longer known.
      if (timer.current !== undefined) { clearTimeout(timer.current); timer.current = undefined; }
      gateRef.current = openGate();
      if (appTimer.current !== undefined) { clearTimeout(appTimer.current); appTimer.current = undefined; }
      appGate.current = openGate();
      idle(undefined);
      return;
    }
    const c = changes(seen.current, agents, attention);
    seen.current = c.next;
    const p = where();
    finishedMarks.apply({ finished: c.finished, resumed: c.resumed, gone: c.gone, seen: inFront(p) ? onScreen.get().visible : undefined });
    readMarks.takeBack(c.resumed);
    readElsewhere();
    const evs = c.events.filter((ev) => audible(ev, soundPrefs.get(), soundPrefs.muted(), p, latest.current.safe));
    if (evs.length > 0) run(gate(gateRef.current, evs, Date.now()));
    if (latest.current.inApp) {
      // One that ended by itself stands nowhere idle and nothing wakes it: told at once, as before. The others: `idle`.
      const ended = (id: string | undefined) => !!agents.find((a) => a.id === id)?.closed;
      const app = c.events.filter((ev) => (ev.kind !== 'finished' || ended(ev.agent)) && notifiable(ev, desktopNotifyPrefs.get(), p, latest.current.safe));
      if (app.length > 0) runApp(gateApp(appGate.current, app, Date.now()));
    }
    idle(c.finished);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [agents, attention, ready, trusted, boards]);

  // Looking at an agent takes its mark away: its view on screen while the window is in front.
  useEffect(() => { if (front) finishedMarks.apply({ seen: screen.visible }); }, [front, screen]);

  // t-13484: and in the person's other windows. Said once for each time it came to rest, whatever clock its machine has.
  const told = useRef(new Map<string, number>());
  useEffect(() => {
    if (!front || !ready) return;
    const looked = agents.filter((a) => screen.visible.has(a.id) && (a.state === 'idle' || a.state === 'finished') && !!a.since && told.current.get(a.id) !== a.since);
    for (const a of looked) told.current.set(a.id, a.since!);
    readMarks.add('seen', looked.filter((a) => !readMarks.seenSince(a.id, a.since!)).map((a) => a.id));
  }, [front, screen, agents, ready]);
  useEffect(() => readMarks.subscribe(readElsewhere), []); // eslint-disable-line react-hooks/exhaustive-deps
  return null;
}
