import { useCallback, useEffect, useRef, useState, type PointerEvent as ReactPointerEvent, type RefObject } from 'react';
import { pastThreshold, movesPanes } from '../layout/paneDrag';
import type { BoardCard } from './boardChores';
import type { ColumnId } from './boardColumns';
import type { BoardMove } from './boardMoves';

const TAB_HOVER_MS = 600;
const SCROLL_EDGE = 36;
const SCROLL_SPEED = 10;
const INTERACTIVE = 'button, a, input, select, textarea, summary, [contenteditable], [role="button"]';

interface Point { x: number; y: number }
export interface BoardDrop { column: ColumnId; before?: string; after?: string; tab?: boolean }
/** What the board draws of a drag. Where the pointer is stays out of it: that changes in every frame, and each change draws every card. */
interface DragView { id: string; title: string; target?: BoardDrop; allowed?: BoardMove }
interface DragActions {
  moveFor: (task: BoardCard, target: BoardDrop) => BoardMove | undefined;
  useTab: (column: ColumnId) => void;
  finish: (task: BoardCard, target: BoardDrop, trigger: HTMLElement) => void;
}

function targetAt(root: HTMLElement, at: Point, dragged: string): BoardDrop | undefined {
  const where = root.ownerDocument.elementFromPoint(at.x, at.y);
  if (!where || !root.contains(where)) return undefined;
  const tab = where.closest<HTMLElement>('[data-lane-tab]');
  const tabColumn = tab?.dataset.laneTab as ColumnId | undefined;
  if (tabColumn) return { column: tabColumn, tab: true };
  const lane = where.closest<HTMLElement>('[data-column]');
  const column = lane?.dataset.column as ColumnId | undefined;
  if (!lane || !column) return undefined;
  if (column !== 'backlog' && column !== 'todo') return { column };
  const cards = [...lane.querySelectorAll<HTMLElement>('[data-task-id]')].filter(card => card.dataset.taskId !== dragged);
  const before = cards.find(card => { const bounds = card.getBoundingClientRect(); return at.y < bounds.top + bounds.height / 2; });
  return before ? { column, before: before.dataset.taskId } : { column, after: cards.at(-1)?.dataset.taskId };
}

function edgeStep(point: number, start: number, end: number): number {
  if (point < start || point > end) return 0;
  if (point - start < SCROLL_EDGE) return -SCROLL_SPEED;
  return end - point < SCROLL_EDGE ? SCROLL_SPEED : 0;
}

function scrollAt(root: HTMLElement, at: Point) {
  const atPoint = root.ownerDocument.elementFromPoint(at.x, at.y);
  if (!atPoint || !root.contains(atPoint)) return;
  const lane = atPoint.closest<HTMLElement>('[data-lane-scroll]');
  if (lane) { const frame = lane.getBoundingClientRect(); lane.scrollTop += edgeStep(at.y, frame.top, frame.bottom); }
  const row = atPoint.closest<HTMLElement>('[data-board-lanes]');
  if (row && row.scrollWidth > row.clientWidth) {
    const frame = row.getBoundingClientRect();
    row.scrollLeft += edgeStep(at.x, frame.left, frame.right);
  }
  // t-12166: a board narrower than one column shows its columns as tabs (t-11729), and their row is wider than the board, so the last
  // tabs are out of view; held at the row's end, a dragged card scrolls it, as it scrolls the columns' row, to reach a tab there.
  const tabs = atPoint.closest<HTMLElement>('.board-lane-tabs');
  if (tabs && tabs.scrollWidth > tabs.clientWidth) {
    const frame = tabs.getBoundingClientRect();
    tabs.scrollLeft += edgeStep(at.x, frame.left, frame.right);
  }
}

/** Pointer events survive the source column being replaced by a tab. Only a completed drag consumes its click. */
export function useBoardDrag(root: RefObject<HTMLDivElement | null>, actions: DragActions, scope: string) {
  const [view, setView] = useState<DragView>();
  const latest = useRef(actions);
  latest.current = actions;
  const stop = useRef<() => void>(undefined);
  const ignoreClick = useRef(false);
  // The dragged card's picture follows the pointer by its own style.
  const pointer = useRef<Point>({ x: 0, y: 0 });
  const picture = useRef<HTMLElement | null>(null);
  const follow = useCallback(() => {
    if (!picture.current) return;
    picture.current.style.left = `${pointer.current.x + 12}px`;
    picture.current.style.top = `${pointer.current.y + 12}px`;
  }, []);
  const ghost = useCallback((el: HTMLElement | null) => { picture.current = el; follow(); }, [follow]);
  useEffect(() => () => stop.current?.(), [scope]);

  function start(event: ReactPointerEvent<HTMLElement>, task: BoardCard, trigger: HTMLElement, title: string) {
    if (stop.current || event.button !== 0 || !event.isPrimary || !movesPanes(event.pointerType)
      || !(event.target instanceof Element) || event.target.closest(INTERACTIVE)
      || !root.current || window.getSelection()?.type === 'Range') return;
    if (!(['backlog', 'todo', 'doing', 'done'] as const).some(column => latest.current.moveFor(task, { column }))) return;
    const board = root.current;
    const from = { x: event.clientX, y: event.clientY };
    const held = event.pointerId;
    let at = from;
    let active = false;
    let frame = 0;
    let hovered: ColumnId | undefined;
    let switchTabAt = 0;

    const cleanup = () => {
      cancelAnimationFrame(frame);
      window.removeEventListener('pointermove', move, true);
      window.removeEventListener('pointerup', up, true);
      window.removeEventListener('pointercancel', cancel, true);
      window.removeEventListener('keydown', key, true);
      window.removeEventListener('blur', cleanup);
      stop.current = undefined;
      if (active) setView(undefined);
    };
    const draw = (now: number) => {
      scrollAt(board, at);
      const target = targetAt(board, at, task.id);
      const allowed = target && latest.current.moveFor(task, target);
      const tab = target?.tab && allowed ? target.column : undefined;
      if (tab !== hovered) { hovered = tab; switchTabAt = now + TAB_HOVER_MS; }
      if (tab && now >= switchTabAt) { latest.current.useTab(tab); switchTabAt = Infinity; }
      pointer.current = at;
      follow();
      setView(previous => previous && previous.target?.column === target?.column && previous.target?.before === target?.before
        && previous.target?.after === target?.after && previous.target?.tab === target?.tab && previous.allowed === allowed
        ? previous : { id: task.id, title, target, allowed });
      frame = requestAnimationFrame(draw);
    };
    const move = (e: PointerEvent) => {
      if (e.pointerId !== held) return;
      at = { x: e.clientX, y: e.clientY };
      if (!active && pastThreshold(from, at)) {
        active = true;
        window.getSelection()?.removeAllRanges();
        frame = requestAnimationFrame(draw);
      }
      if (active) e.preventDefault();
    };
    const up = (e: PointerEvent) => {
      if (e.pointerId !== held) return;
      if (active) {
        e.preventDefault();
        ignoreClick.current = true;
        setTimeout(() => { ignoreClick.current = false; }, 0);
        const target = targetAt(board, { x: e.clientX, y: e.clientY }, task.id);
        if (target) latest.current.finish(task, target, trigger);
      }
      cleanup();
    };
    const cancel = (e: PointerEvent) => { if (e.pointerId === held) cleanup(); };
    const key = (e: KeyboardEvent) => {
      if (e.key !== 'Escape') return;
      if (active) { e.preventDefault(); e.stopImmediatePropagation(); }
      cleanup();
    };

    stop.current = cleanup;
    window.addEventListener('pointermove', move, true);
    window.addEventListener('pointerup', up, true);
    window.addEventListener('pointercancel', cancel, true);
    window.addEventListener('keydown', key, true);
    window.addEventListener('blur', cleanup);
  }

  return { view, start, ignoreClick, ghost };
}
