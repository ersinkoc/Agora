import { useRef, useState } from 'react';
import { PhoneSheet } from '../components/AgentSheet';
import { chosenFilters, unfiltered } from '../components/boardChores';
import { useSharedBoardQuery } from '../components/boardQuery';
import { Button } from '../components/kit';
import { Icon } from '../components/Icon';
import { t } from '../i18n';
import type { BoardModel } from '../net/view';
import { BoardFilters } from '../shell/boardProject';

/** The phone's way to what the window has above its columns: the order, the grouping and the filters of a project's tasks, in a sheet
 *  behind one button that says how many filters are on. */
export function PhoneBoardShow({ board, queryKey }: { board: BoardModel; queryKey: string }) {
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const { query, set } = useSharedBoardQuery(queryKey)!;
  const on = chosenFilters(query);
  const label = t('shell-board-show');
  return <>
    <Button ref={button} size="sm" aria-haspopup="dialog" aria-expanded={open} aria-label={on ? t('phone-board-show-on', { count: on }) : label} data-phone-board-show=""
      onClick={() => setOpen(true)}><Icon name="more" className="size-4" />{label}{on > 0 && <span className="kit-count" aria-hidden>{on}</span>}</Button>
    {open && <PhoneSheet title={label} shownTitle data-phone-board-sheet="" opener={button} onClose={() => setOpen(false)}>
      <BoardFilters board={board} queryKey={queryKey} rows />
      {on > 0 && <div className="px-3 pt-2"><Button className="min-h-11" onClick={() => set({ ...unfiltered(query), text: query.text })}>{t('board-filter-clear')}</Button></div>}
    </PhoneSheet>}
  </>;
}
