// t-15686: Needs you's word that a flow ends soon, or has ended, for its owner. Open flow leads to the flow's page, where the person starts
// it again and signs as always; nothing is prolonged by itself. Later takes the card away until the next stage.
import { createContext, useContext, useEffect, useMemo, useRef, useState, useSyncExternalStore } from 'react';
import { t } from '../i18n';
import type { FlowSource } from '../flows/flowSource';
import { flowEnds, flowEndsLater, flowSince, type FlowEnd } from '../net/flowEnds';
import { visible } from '../net/hidden';
import { visibleText } from '../net/untrustedText';
import { hubNow } from '../net/hubClock';
import { resetShortText } from '../net/quota';
import type { BoardEditApi } from '../net/boardEdit';
import type { BoardModel } from '../net/view';
import { Icon } from './Icon';
import { Button } from './kit';

export interface FlowEndsUi {
  ends: readonly FlowEnd[];
  onOpen: (e: FlowEnd) => void;
  /** The flow whose page was asked for here: the page shows it with the button that gives it more time, once (`onLanded`). */
  asked?: Pick<FlowEnd, 'at' | 'sha'>;
  onLanded?: () => void;
}
export const FlowEnds = createContext<FlowEndsUi>({ ends: [], onOpen: () => {} });

/** How many of them Needs you lists. */
export const useFlowEndCount = (): number => useContext(FlowEnds).ends.length;

/** How long Open flow waits for its page to come: a request that found none is let go, so it never moves the focus on a later visit. */
export const ASKED_MS = 10_000;
export function useAskedFlow(asked: FlowEndsUi['asked'], letGo: () => void): void {
  useEffect(() => {
    if (!asked) return;
    const timer = setTimeout(letGo, ASKED_MS);
    return () => clearTimeout(timer);
  }, [asked]); // eslint-disable-line react-hooks/exhaustive-deps -- one wait for each request
}

/** The ends to tell now, looked at again when the next stage comes (each minute at most apart: a computer that slept wakes up late). */
export function useFlowEnds(source: FlowSource | undefined, boards: readonly BoardModel[], api?: BoardEditApi, live = true): readonly FlowEnd[] {
  const later = useSyncExternalStore(flowEndsLater.subscribe, flowEndsLater.get, flowEndsLater.get);
  const [history, setHistory] = useState(new Map<string, number>());
  const pending = useRef(new Map<string, object>());
  const [tick, setTick] = useState(0);
  const now = source?.now ?? hubNow();
  // eslint-disable-next-line react-hooks/exhaustive-deps -- the clock is read when a stage comes (`tick`) or what it is read against changes
  const { ends, nextAt, reads } = useMemo(() => flowEnds(source, boards, now, later, history), [source, boards, later, tick, history]);
  // Later holds for one wait or pause: once these boards show it over, the next one is told. A window whose link is down holds old boards,
  // and must not let go what another window of this browser put off since.
  useEffect(() => { if (live && source) flowEndsLater.settle(boards); }, [live, source, boards, later]);
  // One read on joining a waiting card. A reply for a card that moved on is no longer its clock.
  useEffect(() => {
    const active = pending.current;
    const keys = new Set(reads?.map(r => r.key));
    for (const key of active.keys()) if (!keys.has(key)) active.delete(key);
    if ([...history.keys()].some(key => !keys.has(key))) setHistory(old => new Map([...old].filter(([key]) => keys.has(key))));
    for (const { key, project, writer, task } of reads ?? []) {
      const read = (writer ? api?.machine?.(writer) : api)?.read;
      if (!read || active.has(key)) continue;
      const token = {};
      active.set(key, token);
      const joined = hubNow();
      const remember = (time: number) => {
        if (active.get(key) === token) setHistory(old => new Map(old).set(key, time || joined));
      };
      void read(project, task).then(result => remember(flowSince(result.history ?? [])), () => remember(joined));
    }
  }, [reads, api, history]);
  useEffect(() => {
    if (nextAt === undefined || source?.now !== undefined) return;
    let timer: ReturnType<typeof setTimeout>;
    const look = () => {
      const left = nextAt - hubNow();
      if (left <= 0) setTick((n) => n + 1); else timer = setTimeout(look, Math.min(left, 60_000));
    };
    look();
    return () => clearTimeout(timer);
  }, [nextAt, source?.now]);
  // The boards change with every event: the same ends stay the same list, so nothing that listens to it looks again.
  const kept = useRef(ends);
  if (JSON.stringify(kept.current) !== JSON.stringify(ends)) kept.current = ends;
  return kept.current;
}

export const flowEndTitle = (e: FlowEnd, now: number): string =>
  t(e.unassigned !== undefined ? 'flow-give-wait' : e.paused ? 'flow-end-paused' : e.over ? 'flow-end-over' : 'flow-end-soon', { name: visible(e.name), time: resetShortText(e.endsAtMs, now) });

/** Every end, one small card each: in Home's list, on the page of every request, in the side panel and on the phone's Home. It is a hint, so
 *  its ground is quiet with the amber icon; full amber only once tasks wait in a flow that has ended, or that stands still. */
export function FlowEndCards() {
  const { ends, onOpen } = useContext(FlowEnds);
  const now = hubNow();
  return <>{ends.map((e) => <section key={e.key} data-flow-end={e.unassigned !== undefined ? 'give' : e.paused ? 'paused' : e.over ? 'over' : 'soon'} aria-label={flowEndTitle(e, now)}
    className={`flex min-w-0 gap-2 rounded-m border px-3 py-2 text-ink ${e.paused || (e.over && e.tasks > 0) ? 'border-needs-you/60 bg-tint-needs' : 'border-line bg-surface-1'}`}>
    <Icon name="flow" className="mt-0.5 size-4 flex-none text-needs-you" />
    <div className="min-w-0 flex-1">
      <p className="m-0 text-sm font-medium wrap-anywhere">{flowEndTitle(e, now)}</p>
      <div className="flex flex-wrap items-center justify-between gap-x-3 gap-y-1">
        {e.unassigned !== undefined ? <span className="wrap-anywhere text-caption">{visibleText(e.unassigned)}</span> : e.pausedTasks ? <ul className="m-0 grid min-w-0 list-none gap-1 p-0 text-caption text-muted">{e.pausedTasks.map(task =>
          <li key={task.id} className="wrap-anywhere"><b dir="auto">{visibleText(task.title)}</b>{task.why && ' · ' + task.why}</li>)}</ul> :
        <span className="text-caption text-muted">{e.paused ? t('flow-line-task-paused', { title: visibleText(e.paused.task) }) : t(e.over ? 'flow-end-over-line' : 'flow-end-soon-line', { count: e.tasks })}</span>}
        <span className="flex gap-1">
          <Button size="sm" onClick={() => onOpen(e)}>{t('flow-end-open')}</Button>
          <Button size="sm" variant="ghost" onClick={() => flowEndsLater.add(e.key)}>{t('attention-later')}</Button>
        </span>
      </div>
    </div>
  </section>)}</>;
}
