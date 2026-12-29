// The board's lanes: a column's mark and name, its head, Add in To do, and the tabs that stand for the columns on a phone.
import { useCallback, useEffect, useRef, useState, type KeyboardEvent as ReactKeyboardEvent, type ReactNode } from 'react';
import { t } from '../i18n';
import type { ColumnId } from './boardColumns';
import type { Lane } from './boardChores';
import { Icon, type IconName } from './Icon';
import { Tag, type Tone } from './kit';
import type { MachineColour } from '../net/machineColour';
import { visible } from '../net/hidden';
import { LaneFold } from './BoardLaneFrame';
import { TABS_REM } from './boardColumnPrefs';
import { MachineDot } from './BoardCard';

// Each column's mark and hue (the kit's tones): Backlog is a neutral fact, To do the person's next (accent), Doing is working blue, Blocked
// waits on other work (idle grey: amber means only "needs you", ADR-0102), Done is finished green. The word and the count say the same,
// so the colour is never the only sign.
const COLUMN_LOOK: Record<ColumnId, { tone: Tone; icon: IconName }> = {
  backlog: { tone: 'plain', icon: 'stack' }, todo: { tone: 'accent', icon: 'step' }, doing: { tone: 'working', icon: 'play' },
  review: { tone: 'plain', icon: 'files' }, blocked: { tone: 'idle', icon: 'lock' }, done: { tone: 'finished', icon: 'check' },
};

// ADR-0163: tabs when the board cannot fit one column and the row's padding (t-11729: two, before; a board between one and two columns
// wide now scrolls sideways, as a wider one does). The pixel minimum keeps compact themes readable; the rem width grows with large text.
export function useBoardTabs(): [boolean, (el: HTMLDivElement | null) => void] {
  const [el, setEl] = useState<HTMLDivElement | null>(null);
  const [tabs, setTabs] = useState(false);
  useEffect(() => {
    if (!el || typeof ResizeObserver === 'undefined') return;
    const style = getComputedStyle(document.documentElement);
    const measure = (width: number) => {
      const rem = parseFloat(style.fontSize) || 16;
      const minimum = parseFloat(style.getPropertyValue('--board-column-min')) || 0;
      const one = Math.max(minimum, TABS_REM * rem) + 1.5 * rem;
      setTabs(width > 0 && width < one);
    };
    const watch = new ResizeObserver(entries => { for (const entry of entries) measure(entry.contentRect.width); });
    watch.observe(el);
    measure(el.getBoundingClientRect().width);
    return () => watch.disconnect();
  }, [el]);
  return [tabs, useCallback((next: HTMLDivElement | null) => setEl(next), [])];
}

/** ADR-0163 follow-up (t-5512): Add inside To do, where the hub keeps To do and this window edits the board. The new task lands there. */
export function AddToTodo({ onAdd, row }: { onAdd: (trigger: HTMLElement) => void; /** A phone's tab: a low-key row, like an empty lane's slot. */ row?: boolean }) {
  const label = t('board-task-add-to', { column: t('board-col-todo') });
  if (row) return <button type="button" data-board-add-todo="row" onClick={event => onAdd(event.currentTarget)}
    className="flex w-full flex-none items-center justify-center gap-1.5 rounded-s border border-dashed border-line px-3 py-2 text-caption text-muted hover:border-line-strong hover:text-ink pointer-coarse:min-h-11">
    <Icon name="plus" className="size-3.5" />{label}</button>;
  return <button type="button" className="ide-iconbtn pointer-coarse:size-11" data-board-add-todo="" aria-label={label} title={label}
    onClick={event => onAdd(event.currentTarget)}><Icon name="plus" /></button>;
}

export const laneLook = (lane: Lane): { tone: Tone; icon: IconName } => lane.by === 'column' ? COLUMN_LOOK[lane.column]
  : lane.by === 'machine' ? { tone: 'plain', icon: 'monitor' }
  : lane.agent || lane.unseen ? { tone: lane.unseen ? 'plain' : 'working', icon: 'terminal' } : { tone: 'plain', icon: 'stack' };
export const laneName = (lane: Lane): string => lane.by === 'column' ? t(`board-col-${lane.column}`)
  : lane.by === 'machine' ? lane.machine.name || t(lane.unseen ? 'board-lane-unseen-machine' : 'board-lane-no-machine') : lane.agent || t(lane.unseen ? 'board-lane-unseen' : 'board-lane-nobody');

export function LaneHead({ lane, id, colours, onAdd, action, onFold }: { lane: Lane; id: string; colours: ReadonlyMap<string, MachineColour>; onAdd?: (trigger: HTMLElement) => void; /** t-10701: the Review column's Choose several. */ action?: ReactNode; /** t-11729: folds the lane to a strip. */ onFold?: () => void }) {
  const look = laneLook(lane);
  const name = laneName(lane);
  const fold = onFold && <LaneFold name={visible(name)} onFold={onFold} />;
  return (
    <h3 id={id} className={`m-0 flex flex-none items-center gap-2 border-b border-edge px-1 pb-2 text-strong font-semibold normal-case tracking-normal text-ink kit-tone-${look.tone}`}>
      <span aria-hidden className="kit-chip size-6!"><Icon name={look.icon} className="size-3.5" /></span>
      {lane.by === 'machine' && lane.machine.id && <MachineDot id={lane.machine.id} colours={colours} />}
      <span className={action ? 'grow basis-max shrink-0' : 'min-w-0 flex-1 truncate'} dir="auto" title={visible(name)}>{visible(name)}</span><Tag>{lane.total}</Tag>
      {onAdd && <AddToTodo onAdd={onAdd} />}
      {action ? <span className="board-review-actions">{action}{fold}</span> : fold}
    </h3>
  );
}

/** docs/ux/phone.md (t-4141): on a phone-narrow window the columns are tabs, each saying its count, and one column shows at a time. One tab
 *  stop; the arrow keys (and Home, End) move and choose, as the Agents list's tabs do. The row scrolls when the names do not fit (a
 *  narrow phone, a longer language): the chosen tab is brought whole into view, since focus alone leaves a half-shown tab where it is. */
export function LaneTabs({ lanes, chosen, idOf, panel, onChoose }: {
  lanes: readonly Lane[];
  chosen: string;
  idOf: (lane: Lane) => string;
  panel: string;
  onChoose: (id: string) => void;
}) {
  const row = useRef<HTMLDivElement>(null);
  useEffect(() => {
    row.current?.querySelector<HTMLElement>('[aria-selected="true"]')?.scrollIntoView?.({ block: 'nearest', inline: 'nearest' });
  }, [chosen]);
  const key = (e: ReactKeyboardEvent<HTMLElement>) => {
    const i = lanes.findIndex(lane => lane.id === chosen);
    const rtl = getComputedStyle(e.currentTarget).direction === 'rtl';
    const step = { ArrowRight: rtl ? -1 : 1, ArrowLeft: rtl ? 1 : -1 }[e.key];
    const next = step !== undefined ? lanes[(i + step + lanes.length) % lanes.length]
      : e.key === 'Home' ? lanes[0] : e.key === 'End' ? lanes[lanes.length - 1] : undefined;
    if (!next) return;
    e.preventDefault();
    onChoose(next.id);
    document.getElementById(idOf(next))?.focus();
  };
  return <div ref={row} role="tablist" aria-label={t('board-lane-tabs')} className="board-lane-tabs">
    {lanes.map(lane => lane.by === 'column' && <button key={lane.id} id={idOf(lane)} type="button" role="tab" data-lane-tab={lane.column}
      aria-selected={lane.id === chosen} aria-controls={lane.id === chosen ? panel : undefined} tabIndex={lane.id === chosen ? 0 : -1}
      onClick={() => onChoose(lane.id)} onKeyDown={key}>
      {t(`board-col-${lane.column}`)}{' '}<span className="board-lane-tabs__count">{lane.total}</span>
    </button>)}
  </div>;
}
