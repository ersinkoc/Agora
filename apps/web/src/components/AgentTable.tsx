// The heads of the Agents list's Table view and its order (docs/ux/agent-cards.md section 8). The rows are the list's own: each is one press
// that opens its agent, with its menu, so the heads are a line of sort presses above a list.
import { useEffect, useMemo, useRef, useState, type FocusEvent, type PointerEvent, type ReactNode } from 'react';
import { t } from '../i18n';
import type { AgentTileModel } from '../model';
import { sortByUrgency } from '../net/fleet';
import { COLUMNS, sortTable, useTableSort, type Column, type Sort } from '../net/listView';
import { searchFold } from '../searchFold';
import type { Facts } from './CardFace';
import { Icon } from './Icon';
import { contextPercent } from './sessionChoice';

/** An agent's value in a column; none stands last whichever way the column runs. */
function valueOf(a: AgentTileModel, by: Column, work?: ReadonlyMap<string, NonNullable<Facts['work']>>): string | number | undefined {
  switch (by) {
    case 'agent': return searchFold(a.name);
    case 'time': return a.since || undefined;
    case 'context': return contextPercent(a.session);
    case 'task': return work?.get(a.id)?.taskId;
    case 'model': return a.model && searchFold(a.model);
    case 'machine': return searchFold(a.machine);
    case 'cpu': return a.resources?.cpuPermille;
    case 'files': return a.git === false ? undefined : a.filesChanged;
    case 'state': return undefined;
  }
}

export function inTableOrder(agents: readonly AgentTileModel[], { by, down }: Sort, work?: ReadonlyMap<string, NonNullable<Facts['work']>>): AgentTileModel[] {
  const list = sortByUrgency(agents);
  if (by === 'state') return down ? list : list.reverse();
  const values = new Map(list.map((a) => [a, valueOf(a, by, work)]));
  const order = new Intl.Collator(undefined, { numeric: true });
  return list.sort((x, y) => {
    const a = values.get(x), b = values.get(y);
    if (a === undefined || b === undefined) return Number(a === undefined) - Number(b === undefined);
    const way = typeof a === 'number' && typeof b === 'number' ? a - b : order.compare(String(a), String(b));
    return down ? -way : way;
  });
}

/** `agents` as `ids` had them; one that came since stands last, in the table's order. */
export function inHeldOrder(agents: readonly AgentTileModel[], ids: readonly string[]): AgentTileModel[] {
  const at = new Map(ids.map((id, i) => [id, i]));
  return [...agents].sort((x, y) => (at.get(x.id) ?? ids.length) - (at.get(y.id) ?? ids.length));
}

/** A finger's own click comes after its pointer has left. */
const FINGER_MS = 600;
/** The rows in the table's order. While the pointer or the keyboard is in them the order stays, so a reading never puts another agent under a
 *  press; it is made anew when they leave, or at a press on a head. */
export function TableRows({ agents, work, order, children }: { agents: readonly AgentTileModel[]; work?: ReadonlyMap<string, NonNullable<Facts['work']>>; order?: (rows: AgentTileModel[], sort: Sort) => AgentTileModel[]; children: (rows: AgentTileModel[], sort: Sort, held: boolean) => ReactNode }) {
  const { by: column, down } = useTableSort();
  const by = `${column} ${down}`;
  const [held, setHeld] = useState<{ by: string; ids: readonly string[] }>();
  const inside = useRef({ pointer: false, keys: false });
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  useEffect(() => () => clearTimeout(timer.current), []);
  const sorted = useMemo(() => {
    const sort = { by: column, down };
    const rows = inTableOrder(agents, sort, work);
    return order ? order(rows, sort) : rows;
  }, [agents, column, down, work, order]);
  const rows = useMemo(() => held?.by === by ? inHeldOrder(sorted, held.ids) : sorted, [sorted, held, by]);
  const enter = (who: 'pointer' | 'keys') => {
    clearTimeout(timer.current);
    inside.current[who] = true;
    if (held?.by !== by) setHeld({ by, ids: rows.map((a) => a.id) });
  };
  const leave = (who: 'pointer' | 'keys', after = 0) => {
    inside.current[who] = false;
    if (inside.current.pointer || inside.current.keys) return;
    clearTimeout(timer.current);
    if (after) timer.current = setTimeout(() => setHeld(undefined), after);
    else setHeld(undefined);
  };
  return <div onPointerEnter={() => enter('pointer')} onPointerLeave={(e: PointerEvent) => leave('pointer', e.pointerType === 'mouse' ? 0 : FINGER_MS)}
    onFocus={(e: FocusEvent) => { if (e.target.matches(':focus-visible')) enter('keys'); }}
    onBlur={(e: FocusEvent<HTMLElement>) => { if (inside.current.keys && !e.currentTarget.contains(e.relatedTarget)) leave('keys'); }}>{children(rows, { by: column, down }, held?.by === by)}</div>;
}

export function TableHead() {
  const sort = useTableSort();
  return <div className="agent-table__head @container" role="group" aria-label={t('list-view-sort')}>
    <span className="agent-table__row">
      {COLUMNS.map((c) => <button key={c} type="button" data-cell={c} data-sort={c} aria-pressed={sort.by === c} onClick={() => sortTable(c)}
        title={t('list-view-sort-by', { column: t(`list-view-col-${c}`) })}>
        <span className="truncate">{t(`list-view-col-${c}`)}</span>
        {sort.by === c && <><Icon name="chevron" className={`size-3 flex-none ${sort.down ? 'rotate-90' : '-rotate-90'}`} /><span className="sr-only">{t(sort.down ? 'list-view-sort-down' : 'list-view-sort-up')}</span></>}
      </button>)}
    </span>
  </div>;
}
