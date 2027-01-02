import { useCallback, useMemo, useState, type ReactNode } from 'react';
import { t } from '../../i18n';
import { Icon } from '../Icon';

// The parts of a place's list (ADR-0024 Amendment C, rule 2), around the kit's ListRow: the overview row first (ListRow `overview`), then
// groups under a quiet head with their count, filter chips above (SegmentedControl `chips`), and the bar of what can be done to the rows
// a person chose. A place draws its list with these and nothing of its own.

/** A group's head in a list: its name and, at the end, how many it holds. `tone="needs"` only where the group is what needs the person.
 *  `action`: one quiet button after the count that opens the whole group (Home's Needs you: every request as a card, t-11691). */
export function ListGroup({ label, count, note, tone, action }: { label: ReactNode; count?: number; /** A word beside the count, where the rows are another number (t-19180). */ note?: string; tone?: 'needs'; action?: ReactNode }) {
  return <div className={note ? 'kit-group kit-group--note' : 'kit-group'}>
    <span className="kit-group__label">{label}</span>
    {count !== undefined && <span className={`kit-count${tone === 'needs' ? ' kit-count--needs' : ''}`}>{count}</span>}
    {note && <span className="kit-group__note">{note}</span>}
    {action}
  </div>;
}

/** The rows a person chose in a list, by id (`initial` at first): kept while they still exist (`keep` drops the ones gone). */
export function useRowChoice<T extends string = string>(initial?: readonly T[]) {
  const [chosen, setChosen] = useState<ReadonlySet<T>>(() => new Set(initial));
  const toggle = useCallback((id: T) => setChosen((was) => {
    const next = new Set(was);
    if (next.has(id)) next.delete(id); else next.add(id);
    return next;
  }), []);
  const clear = useCallback(() => setChosen((was) => (was.size ? new Set() : was)), []);
  const keep = useCallback((ids: readonly T[]) => setChosen((was) => {
    const live = [...was].filter((id) => ids.includes(id));
    return live.length === was.size ? was : new Set(live);
  }), []);
  return useMemo(() => ({ chosen, has: (id: T) => chosen.has(id), toggle, clear, keep }), [chosen, toggle, clear, keep]);
}

/** The bar shown while rows are chosen: how many, what can be done to all of them (the place's buttons), and Clear. It is a toolbar
 *  named by its count. The count is said to a screen reader through a status line that is there from the start, so the first choice is
 *  said too (a status put in with its words is often not). Only that empty line is drawn while none is chosen. */
export function BulkBar({ count, children, onClear }: { count: number; children: ReactNode; onClear: () => void }) {
  const words = count > 0 ? t('kit-bulk-chosen', { count }) : '';
  return <div className="contents">
    <span className="sr-only" role="status">{words}</span>
    {count > 0 && <div className="kit-bulk" role="toolbar" aria-label={words} data-bulk="">
      <span className="kit-bulk__count" aria-hidden="true">{words}</span>
      <span className="kit-bulk__actions">{children}</span>
      <button type="button" className="ide-iconbtn kit-bulk__clear" onClick={onClear} aria-label={t('kit-bulk-clear')} title={t('kit-bulk-clear')}>
        <Icon name="close" className="size-3.5" />
      </button>
    </div>}
  </div>;
}

/** Which things a setting changes (rule 3): "Applies to" and its scope in bold, then where the same setting is for more of them, if
 *  anywhere (`wider`, a link). Drawn above the settings it is about. */
export function AppliesTo({ scope, wider }: { scope: ReactNode; wider?: ReactNode }) {
  return <p className="kit-applies" data-applies-to="">
    <Icon name="info" className="kit-applies__icon" />
    <span>{t('kit-applies-to')} <b>{scope}</b>{wider ? <> · {wider}</> : null}</span>
  </p>;
}
