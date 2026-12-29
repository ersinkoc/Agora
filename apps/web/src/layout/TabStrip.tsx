import { useCallback, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react';
import { t } from '../i18n';
import { Icon } from '../components/Icon';
import { Menu, type MenuItem } from './Menu';
import { StateMark } from '../components/StateBadge';
import type { UiState } from '../model';
import { moreRoom, squeezeLevel, stripOverflow, tabSignal } from './overflow';
import { onFontsLoaded } from '../design/fontsLoaded';

// `word`: the state's own words where they differ from its name (an agent stopped with its machine, `shownState`).
export interface StripTab { id: string; label: string; active: boolean; state?: UiState; word?: string; failed?: boolean }

const MAX_MEASURE_CHANGES = 8;
type Measurement = ReturnType<typeof stripOverflow>;
const scrollOnly: Measurement = { start: false, end: false, overflowing: false, hidden: [] };
Object.freeze(scrollOnly.hidden);
Object.freeze(scrollOnly);

// The tab row of a group. When the tabs are wider than the space they scroll sideways, the edge that has more fades, the tab in front is
// always brought into view, and a "more" menu lists the tabs that are cut off so none is out of reach (also on a touch screen). The tabs
// themselves (drag, close, keys) are the caller's; this only owns the strip around them.
export function TabStrip({ tabs, onPick, children, trailing }: { tabs: readonly StripTab[]; onPick: (id: string) => void; children: ReactNode; trailing?: ReactNode }) {
  const strip = useRef<HTMLDivElement>(null);
  const moreBox = useRef<HTMLSpanElement>(null);
  const [edges, setEdges] = useState(scrollOnly);
  const hiddenIds = edges.hidden;
  const pass = useRef({ last: scrollOnly, changes: 0, warned: false });
  const held = useRef<{ width: number; tabs: readonly StripTab[]; spans: { left: number; right: number }[] } | null>(null);
  const front = tabs.find((x) => x.active)?.id;
  const frontRef = useRef(front);
  frontRef.current = front;
  const tabsRef = useRef(tabs);
  tabsRef.current = tabs;
  const measure = useCallback(() => {
    const el = strip.current;
    if (!el) return;
    // t-4664: the tabs never shrink to fit (app.css `.tab-strip .ide-tab`): a name is whole, or its tab is out of view and the "more"
    // menu lists it. Whether they shrank was once decided here from a width the "more" button itself changed, so Chromium and WebKit
    // came to different answers.
    // t-5159: a tab the strip holds narrower than its parts (the tab in front, in a narrow pane) gives way in steps until nothing in it
    // crosses its frame (app.css `.pane-tab[data-squeeze]`); a tab with room shows everything.
    for (const x of tabsRef.current) {
      const n = document.getElementById(`tab-${x.id}`);
      if (!n) continue;
      const level = squeezeLevel((l) => {
        if (l) n.setAttribute('data-squeeze', String(l)); else n.removeAttribute('data-squeeze');
        return n.scrollWidth <= n.clientWidth + 1;
      }, (l) => ![...n.querySelectorAll(`[data-pane-name], [data-pane-name] .truncate${l ? '' : ', [data-agent-number]'}`)].some((w) => w.scrollWidth > w.clientWidth + 1));
      if (level) n.setAttribute('data-squeeze', String(level)); else n.removeAttribute('data-squeeze');
    }
    const box = el.getBoundingClientRect();
    const spans = tabsRef.current.map((x) => { const r = document.getElementById(`tab-${x.id}`)?.getBoundingClientRect(); return { id: x.id, left: r?.left ?? 0, right: r?.right ?? 0 }; });
    // The "more" button's own width counts as room: measured on the strip it narrows, it would keep itself after the row got wider (t-4664).
    // Only the room it really took from the strip counts: in a row too narrow for the strip it took none (t-12201).
    const more = moreBox.current;
    const row = el.parentElement;
    const others = row ? [...row.children].reduce((sum, c) => (c === el || c === more ? sum : sum + c.getBoundingClientRect().width), 0) : 0;
    const moreWidth = more?.getBoundingClientRect().width ?? 0;
    let next = stripOverflow(el, box, spans, row ? moreRoom(row.getBoundingClientRect().width, others, moreWidth) : moreWidth);
    // Layout effects run synchronously through nested renders. Bound changes to the whole measurement (even a
    // changing list of cut tabs can loop), then leave every tab in the scrollable row until the next task.
    const run = pass.current;
    const prev = run.last; // Only measure writes edges. Compare with the last requested state even before React commits it.
    // t-12431: remember the unbuttoned layout once it settles. A status tick alone must not restart eight renders.
    // Only compare in a later task. The button itself may resize the row, the trailing controls and the tabs.
    const last = held.current;
    const tabs = tabsRef.current;
    if (last && run.changes === 0 && (Math.abs(last.width - box.width) > 1 || last.tabs.length !== tabs.length
      || tabs.some((tab, i) => tab.id !== last.tabs[i]?.id || tab.label !== last.tabs[i]?.label || tab.active !== last.tabs[i]?.active)
      || spans.some((s, i) => {
        const old = last.spans[i];
        return !old || Math.abs((s.right - s.left) - (old.right - old.left)) > 1;
      }))) held.current = null;
    if (!more && run.changes >= MAX_MEASURE_CHANGES) held.current = { width: box.width, tabs, spans };
    if (held.current || run.changes >= MAX_MEASURE_CHANGES) next = scrollOnly;
    if (prev.start !== next.start || prev.end !== next.end || prev.overflowing !== next.overflowing ||
        prev.hidden.length !== next.hidden.length || prev.hidden.some((id, i) => id !== next.hidden[i])) {
      if (++run.changes === 1) queueMicrotask(() => { run.changes = 0; });
      if (run.changes === MAX_MEASURE_CHANGES) {
        next = scrollOnly;
        if (!run.warned) {
          run.warned = true;
          console.warn('TabStrip: unstable layout, using horizontal scrolling');
        }
      }
      run.last = next;
      setEdges(next);
    }
    // A tab that is only partly in view would show a fragment of its title: it is not drawn (the "more" menu lists it) until scrolled whole into view.
    for (const x of tabsRef.current) { const n = document.getElementById(`tab-${x.id}`); if (n) n.toggleAttribute('data-cut', next.hidden.includes(x.id) && !x.active); }
  }, []);
  useLayoutEffect(measure);
  useEffect(() => {
    const el = strip.current;
    if (!el || typeof ResizeObserver === 'undefined') return;
    // A strip that got narrower keeps the tab in front in view, so the others (cut off, drawn in the "more" menu) are what leave.
    const ro = new ResizeObserver(() => { measure(); document.getElementById(`tab-${frontRef.current}`)?.scrollIntoView?.({ inline: 'nearest', block: 'nearest' }); });
    ro.observe(el);
    // A font that arrives late (the window's own Inter) widens or narrows the names but not the strip, so no resize fires: without this
    // a tab kept the give-way it chose in the fallback font and its name was cut with its number still shown (t-5159; 3a23d378d).
    const stopFonts = onFontsLoaded(measure);
    return () => { stopFonts(); ro.disconnect(); };
  }, [measure]);
  useEffect(() => { if (front) document.getElementById(`tab-${front}`)?.scrollIntoView?.({ inline: 'nearest', block: 'nearest' }); }, [front, tabs.length]);

  // The menu lists the tabs that are cut off, each with its state (a mark and in words), so one that needs you is never out of reach unseen.
  const hidden = (): MenuItem[] => tabs.filter((x) => hiddenIds.includes(x.id)).map((x) => ({
    id: x.id, label: x.label, checked: x.active, run: () => onPick(x.id),
    lead: x.state ? <StateMark state={x.state} failed={x.failed} /> : undefined,
    hint: x.state ? (x.failed ? t('state-failed') : x.word ?? t(`state-${x.state}`)) : undefined,
  }));
  const signal = tabSignal(tabs.map((x) => ({ id: x.id, needsYou: x.state === 'needs-you' && !x.failed, failed: x.failed, working: x.state === 'working' && !x.failed })), hiddenIds);
  const signalWord = signal === 'needs-you' ? t('ide-more-tabs-needs') : signal === 'failed' ? t('ide-more-tabs-failed') : signal === 'working' ? t('ide-more-tabs-working') : '';

  return (
    <div className="tab-row flex min-w-0 flex-1 items-stretch">
      <div ref={strip} role="tablist" aria-label={t('console-agents')} onScroll={measure} data-fade-start={edges.start || undefined} data-fade-end={edges.end || undefined}
        className="tab-strip flex min-w-0 flex-1 overflow-x-auto quiet-scroll">
        {children}
      </div>
      {/* t-3977 (the pane strip): "+N ▾" says how many tabs it holds. Its width does not depend on N (app.css `.tab-more`), so its count
          coming and going never moves the strip it measures. */}
      {edges.overflowing && <span ref={moreBox} className="flex flex-none items-center"><Menu label={`${hiddenIds.length ? `+${hiddenIds.length} ` : ''}${t('ide-more-tabs')}${signalWord ? `: ${signalWord}` : ''}`} items={hidden} align="end" className="ide-iconbtn tab-more relative">
        {hiddenIds.length > 0 && <span aria-hidden className="tab-more__count">+{hiddenIds.length}</span>}<Icon name="chevronDown" />{signal && <span aria-hidden data-signal={signal} className={`absolute end-0.5 top-0.5 size-2 rounded-full ${signal === 'needs-you' ? 'bg-needs-you' : signal === 'failed' ? 'bg-ink' : 'bg-working'}`} />}
      </Menu></span>}
      {trailing}
    </div>
  );
}
