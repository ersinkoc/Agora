// t-4149 (docs/ux/shell-chrome.md "Loading"): what Agents shows while the window waits for the hub's first word and knows nothing yet.
// The list's and the pane's shape in grey, the kit's Skeleton (it pulses softly, and is still for people who asked for less motion), and
// only after 300 ms: a load faster than that shows nothing, so it never flashes.
import { useEffect, useState } from 'react';
import { t } from '../i18n';
import { Skeleton } from '../components/EmptyState';
import { emptyKind } from '../net/fleet';
import type { PanelState } from '../layout/panels';

/** How long a wait shows nothing before its grey shape. */
export const LOADING_SHAPE_AFTER_MS = 300;

/** The window has not heard from the hub yet and knows no machine, agent or request: the same wait the old frame's Home calls
 *  "connecting". Anything known, or the hub answering (live or not), draws the real list and panes. */
export const waitingForFleet = (s: Pick<PanelState, 'link' | 'fleet' | 'machines' | 'approvals'>): boolean =>
  emptyKind(s.link, s.fleet.length + s.approvals.length, s.machines.length) === 'connecting';

function useShownAfter(ms: number): boolean {
  const [shown, setShown] = useState(false);
  useEffect(() => {
    const id = window.setTimeout(() => setShown(true), ms);
    return () => window.clearTimeout(id);
  }, [ms]);
  return shown;
}

// The list: rows of a state dot, a name and a shorter line, as the Agents list draws an agent.
const ROWS = ['w-3/5', 'w-2/5', 'w-1/2', 'w-2/3', 'w-1/3', 'w-1/2'];
// The pane: its slim info line, then the lines of a terminal.
const LINES = ['w-4/5', 'w-3/5', 'w-2/3', 'w-1/2', 'w-3/4', 'w-2/5'];

/** The list's grey shape; it says "Loading your fleet…" once, in words, for a screen reader. */
export function LoadingList() {
  const shown = useShownAfter(LOADING_SHAPE_AFTER_MS);
  return <div className="grid content-start gap-1 px-2 py-2" role="status" aria-busy="true" data-loading="list">
    <span className="sr-only">{t('fleet-loading')}</span>
    {shown && ROWS.map((w, i) => <div key={i} className="flex h-8 items-center gap-2 px-1" aria-hidden="true">
      <Skeleton className="size-2 flex-none rounded-full" /><Skeleton className={`h-3 ${w}`} />
    </div>)}
  </div>;
}

/** The pane's grey shape, hidden from a screen reader (the list says it once). */
export function LoadingPane() {
  const shown = useShownAfter(LOADING_SHAPE_AFTER_MS);
  return <div className="flex min-h-0 min-w-0 flex-1 flex-col" aria-hidden="true" data-loading="pane">
    {shown && <>
      <div className="flex h-6 flex-none items-center gap-2 border-b border-line px-3"><Skeleton className="h-3 w-24" /><Skeleton className="h-3 w-16" /></div>
      <div className="grid content-start gap-2.5 p-3">{LINES.map((w, i) => <Skeleton key={i} className={`h-3 ${w}`} />)}</div>
    </>}
  </div>;
}
