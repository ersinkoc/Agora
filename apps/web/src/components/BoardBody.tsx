// A project's board: its lanes and cards, what a person may do with them, and the dialogs they open.
import { BoardEditAwayContext, BoardEditContext } from './boardContexts';
import { useCallback, useContext, useEffect, useId, useLayoutEffect, useMemo, useRef, useState, useSyncExternalStore, type ReactNode } from 'react';
import { t } from '../i18n';
import type { BoardModel, BoardTaskModel } from '../net/view';
import { COLUMN_PAGE, STAGE_TODO, TITLE_MAX, columnOf, type ColumnId, plainProse } from './boardColumns';
import { ALL_TASKS, backlog, choreTasks, filtering, lanesOf, unfiltered, type BoardCard, type BoardQuery, type Lane } from './boardChores';
import { dropFor, type BoardMove, type BoardMoveRights } from './boardMoves';
import { useBoardDrag, type BoardDrop } from './boardDrag';
import { takeAddTask, takeOpenTask, useAddTaskAsk, useOpenTaskAsk, useSharedBoardQuery } from './boardQuery';
import { useCanGive } from './GiveTask';
import { giveAsk, giveTaskOf, offersLocalGive } from '../net/give';
import { Icon } from './Icon';
import { Button, EmptyState } from './kit';
import { assignMachineColours, useMachineColours } from '../net/machineColour';
import { BoardReviewContext, reviewMayDecide, type ReviewAsk } from './BoardReview';
import { useReviewBatch } from './ReviewBatch';
import { visible } from '../net/hidden';
import { BoardFlowLine } from '../flows/FlowBoard';
import { blockedByFlow } from '../flows/flow';
import { flowKey as flowKeyOf } from '../flows/flowSource';
import { hubNow } from '../net/hubClock';
import { ArchiveDone, archivableDone } from './ArchiveDone';
import { boardProblem, boardText, type BoardEditApi } from '../net/boardEdit';
import { BoardLateEdits, BoardTaskDialog, taskIsStale, type TaskIntent } from './BoardTaskDetails';
import { FoldedLane, LaneEdge, laneStyle } from './BoardLaneFrame';
import { isFolded, useLanePrefs } from './boardColumnPrefs';
import { isNarrow, subscribeNarrow } from '../shell/nav';
import { useBoardTabs, LaneTabs, laneLook, laneName, LaneHead, AddToTodo } from './BoardLanes';
import { useBoardCards, boardGroups, BoardTools } from './BoardTools';
import { stageOf, Card } from './BoardCard';

/** A board's columns. With `queryKey` the filter is the one the window's second area also shows (t-4304, `boardQuery.ts`): the agent,
 *  machine, role, label and priority filters, the order and the grouping are then there (t-4357), and so is Add task (the second area's
 *  head asks for its dialog here); this bar keeps the search. `ownAdd`: a phone has no second area, so Add task stays in this bar. */
export function BoardColumns({ board, onNavigate, queryKey, ownAdd, tools, order, onOpenFlow }: { board: BoardModel; onNavigate?: () => void; queryKey?: string; ownAdd?: boolean; /** Beside the search: the window's filters, the phone's Show. */ tools?: ReactNode; /** At the row's end: the window's columns, order and more filters. */ order?: ReactNode; /** t-6005: opens the project's Flow page. */ onOpenFlow?: () => void }) {
  const [shown, setShown] = useState<Record<string, number>>({});
  const [ownQuery, setOwnQuery] = useState<BoardQuery>(ALL_TASKS);
  const shared = useSharedBoardQuery(queryKey);
  const query = shared ? shared.query : ownQuery;
  const setQuery = shared ? shared.set : setOwnQuery;
  const [selected, setSelected] = useState<string>();
  const [reveal, setReveal] = useState<{ id: string }>();
  // t-4141: the column a phone-narrow window shows; none chosen yet is the first that holds a task.
  const [laneTab, setLaneTab] = useState<string>();
  const narrow = useSyncExternalStore(subscribeNarrow, isNarrow, () => false);
  const root = useRef<HTMLDivElement>(null);
  const [needsTabs, measured] = useBoardTabs();
  // t-11729: each lane's width and fold, as the person left them on this board.
  const [lanePrefs, setLanePref] = useLanePrefs(`${board.writer?.id ?? 'hub'}:${board.projectId}`);
  const [rowEl, setRowEl] = useState<HTMLDivElement | null>(null);
  const laneRow = useRef<HTMLDivElement | null>(null);
  laneRow.current = rowEl;
  const [rowEdges, setRowEdges] = useState({ start: false, end: false });
  const measureRow = useCallback(() => {
    const el = laneRow.current;
    if (!el) return;
    // In a right-to-left page scrollLeft runs from 0 down to minus the overflow.
    const from = Math.abs(el.scrollLeft);
    const more = el.scrollWidth - el.clientWidth;
    const start = from > 1;
    const end = from < more - 1;
    setRowEdges((was) => (was.start === start && was.end === end ? was : { start, end }));
  }, []);
  useLayoutEffect(measureRow);
  useEffect(() => {
    if (!rowEl || typeof ResizeObserver === 'undefined') return;
    const watch = new ResizeObserver(measureRow);
    watch.observe(rowEl);
    return () => watch.disconnect();
  }, [rowEl, measureRow]);
  const frame = useCallback((el: HTMLDivElement | null) => { root.current = el; measured(el); }, [measured]);
  const headingPrefix = useId();
  const editing = useContext(BoardEditContext);
  const reviewApi = useContext(BoardReviewContext);
  // ADR-0163 (t-6186): a machine's own board takes the owner's edits where that machine offers them (`board.stage.v1`), sent to it.
  const writerId = board.writer?.id;
  const api = useMemo(() => writerId ? editing?.machine?.(writerId) : editing, [writerId, editing]);
  // F518994: an open dialog alone goes on over a dropped link, with the held edits in their away form; the board's buttons read `api`.
  const awayEditing = useContext(BoardEditAwayContext);
  const awayApi = useMemo(() => writerId ? awayEditing?.machine?.(writerId) : awayEditing, [writerId, awayEditing]);
  const dialogEdits = api ?? awayApi;
  // Where a person moves and adds cards: the hub's shared board, or a machine's own board that takes it.
  const editable = !!board.shared || !!board.writer;
  // ADR-0155 point 10: each card says its holder's team role, and the Board filters by it.
  const tasks = useBoardCards(board);
  const [dialog, setDialog] = useState<{ task?: string; lookup?: boolean; intent?: TaskIntent; todo?: boolean; trigger: HTMLElement }>();
  // ADR-0163: To do shows where the board's writer keeps the stage: the hub, or a machine that offers it (t-6186).
  const todo = editable && !!api?.stage;
  const [reviewMove, setReviewMove] = useState<{ task: string; ask: ReviewAsk }>();
  const [moveStatus, setMoveStatus] = useState('');
  const placePending = useRef(false);
  const editGen = useRef(0);
  const [now, setNow] = useState(hubNow);
  const anyClaims = board.tasks.some(task => task.status === 'claimed');
  const statusOf = useCallback((id: string) => board.tasks.find(task => task.taskId === id)?.status, [board.tasks]);
  useEffect(() => {
    if (!anyClaims) return;
    setNow(hubNow());
    const clock = setInterval(() => setNow(hubNow()), 30_000);
    return () => clearInterval(clock);
  }, [anyClaims]);
  const boardTask = dialog?.task ? board.tasks.find(task => task.id === dialog.task) : undefined;
  // F518994: a task deleted while its dialog is open stays shown as it was last, so what was typed is seen before it goes.
  const lastTask = useRef<BoardTaskModel | undefined>(undefined);
  useLayoutEffect(() => { if (boardTask) lastTask.current = boardTask; }, [boardTask]);
  const dialogTask = boardTask ?? (dialog?.task && lastTask.current?.id === dialog.task ? lastTask.current : undefined);
  // Said only with the live edits back: until then (the return's snapshot and the rows that follow it) a missing task is not yet news.
  const dialogGone = !!dialogTask && !boardTask && !!api;
  // t-6381 (#1279): a card on a machine's own board opens its details read from that machine, read-only: the hub board's edits
  // (Edit task, Archive, the backlog moves) are not offered there, since that board keeps no Archive and its moves are on the card.
  // t-6432: a person's Mark done or Send to review moved there from the card is asked in them, at the claim revision read.
  const detailsApi = useMemo(() => writerId && dialogEdits
    ? { ...(dialogEdits.read ? { read: dialogEdits.read } : {}), ...(dialogEdits.finish ? { finish: dialogEdits.finish } : {}), ...(dialogEdits.away ? { away: true as const } : {}) }
    : dialogEdits, [writerId, dialogEdits]);
  const projectMachines = useMemo(() => {
    const ids = new Set(board.folders.map(folder => folder.nodeId));
    for (const task of board.tasks) if (task.machine) ids.add(task.machine.id);
    return [...ids];
  }, [board.folders, board.tasks]);
  const chosenColours = useMachineColours();
  const colours = useMemo(() => assignMachineColours(board.machineIds ?? projectMachines, chosenColours), [board.machineIds, projectMachines, chosenColours]);
  const groups = boardGroups(board);
  const activeQuery = groups.includes(query.group) ? query : { ...query, group: 'column' } as const;
  const changeQuery = (next: BoardQuery) => { setQuery(next); setShown({}); setReveal(undefined); setReviewMove(undefined); setMoveStatus(''); };
  // Each project starts with its full board.
  // A shared query is already the board's own (`boardQuery.ts`), and the second area may have set it before the columns open.
  useEffect(() => {
    editGen.current += 1;
    placePending.current = false;
    setShown({}); setOwnQuery(ALL_TASKS); setSelected(undefined); setReveal(undefined); setDialog(undefined); setLaneTab(undefined); setReviewMove(undefined); setMoveStatus('');
    return () => {
      editGen.current += 1;
      placePending.current = false;
    };
  }, [board.projectId, board.writer?.id]);
  useLayoutEffect(() => {
    if (!reveal) return;
    const buttons = root.current?.querySelectorAll<HTMLButtonElement>('[data-task-select]');
    if (buttons) [...buttons].find(button => button.dataset.taskSelect === reveal.id)?.focus();
  }, [reveal]);
  const focusParent = (id: string) => {
    const parent = board.tasks.find(task => task.id === id);
    if (!parent) return;
    if (!choreTasks(tasks.filter(task => task.id === id), activeQuery).length) changeQuery(unfiltered(activeQuery));
    setSelected(id);
    setReveal({ id });
    setLaneTab(`col:${columnOf(parent, todo)}`);
  };
  const lanes = lanesOf(tasks, activeQuery, shown, board.reviewEnabled, reveal?.id, todo);
  // t-10701: several reports in Review chosen and accepted together; Shift chooses a run of them in the column's order.
  const reviewLane = lanes.find(lane => lane.by === 'column' && lane.column === 'review');
  const batch = useReviewBatch(board, useMemo(() => reviewLane?.cards.map(card => card.id) ?? [], [reviewLane]));
  // ADR-0095 Amendment A (t-2315): a local board's card is given on its writer's machine, while the hub published that machine's link with
  // `task.dispatch.local_writer.v1`.
  const canGive = useCanGive(board.writer && !offersLocalGive(board.writer.id) ? '' : board.projectId, board.writer?.id);
  const inOrder = activeQuery.group === 'column' && activeQuery.sort === 'added' && !filtering(activeQuery);
  const openQueue = useMemo(() => backlog(board.tasks), [board.tasks]);
  const openPositions = useMemo(() => new Map(openQueue.map((task, position) => [task.id, position])), [openQueue]);
  // ADR-0163: `rank` orders each of Backlog and To do. A column's queue is the open tasks in it, in the board's order; a place before a
  // card past its last one is before the next open task of the whole board, so the order stays one order.
  const queues = useMemo(() => {
    const by = new Map<ColumnId, BoardTaskModel[]>();
    for (const task of openQueue) { const at = columnOf(task, todo); by.set(at, [...(by.get(at) ?? []), task]); }
    return by;
  }, [openQueue, todo]);
  const queueOf = (task: BoardTaskModel) => { const at = columnOf(task, todo); return at === 'backlog' || at === 'todo' ? queues.get(at) ?? [] : []; };
  const beforeAt = (queue: readonly BoardTaskModel[], to: number) => {
    if (to < queue.length) return queue[to]?.taskId ?? '';
    const last = queue.at(-1);
    const after = last ? openPositions.get(last.id) : undefined;
    return after === undefined ? '' : openQueue[after + 1]?.taskId ?? '';
  };
  const rightsFor = (task: BoardCard): BoardMoveRights => {
    const recorded = !!task.taskId && !task.taskId.startsWith('local:');
    const review = !!task.taskId && task.review?.state === 'pending' && reviewMayDecide(reviewApi, board.writer?.id, board.frozen);
    const shapes = recorded && editable && !!api?.edit && !board.frozen;
    // ADR-0163 Amendment A: the owner's own Mark done and Send to review, on a hub that takes them; Review needs a board with Review.
    // t-6432: on a machine's own board too, where that machine takes them (`board.finish.v1`, t-6360: its `finish` is the window's
    // only there).
    const finishes = recorded && (!!board.shared || !!board.writer) && !!api?.finish && !board.frozen;
    // t-16645: a board that is neither shared nor a machine's own is one machine's agents' alone: the hub lists its cards and holds no
    // claim to take back. The details offer it still, once they have read a claim.
    return { give: canGive && !board.frozen, 'take-back': recorded && (!!board.shared || !!board.writer) && !!api?.takeBack && !board.frozen,
      return: review, accept: review, place: shapes && inOrder, stage: shapes && todo, reopen: shapes && todo,
      'mark-done': finishes, 'send-to-review': finishes && !!board.reviewEnabled };
  };
  const moveFor = (task: BoardCard, target: BoardDrop) => dropFor(columnOf(task, todo), target.column, rightsFor(task), stageOf(task));
  const sendEdit = async (request: Parameters<NonNullable<BoardEditApi['edit']>>[1]) => {
    if (!api?.edit || placePending.current) return;
    placePending.current = true;
    const mine = editGen.current;
    try { await api.edit(board.projectId, request); }
    catch (error) { if (editGen.current === mine) setMoveStatus(boardText(boardProblem(error))); }
    finally { if (editGen.current === mine) placePending.current = false; }
  };
  const place = async (task: BoardCard, beforeTaskId: string) => {
    if (!task.taskId || !rightsFor(task).place) return;
    await sendEdit({ place: { taskId: task.taskId, beforeTaskId } });
  };
  const toTodo = (task: BoardCard) => async () => {
    if (task.taskId && api?.edit) await api.edit(board.projectId, { change: { taskId: task.taskId, stage: STAGE_TODO } });
  };
  const activeDialog = dialog && dialogEdits && detailsApi && (!dialog.task || dialogTask) &&
    <BoardTaskDialog key={dialog.task ?? (dialog.lookup ? 'lookup' : dialog.todo ? 'create-todo' : 'create')} board={board} task={dialogTask} api={dialog.task ? detailsApi : dialogEdits}
      onGiveBack={boardTask && rightsFor(boardTask).stage && !api?.away && blockedByFlow(boardTask) ? toTodo(boardTask) : undefined}
      {...(dialogGone ? { gone: true } : {})}
      lookup={dialog.lookup} intent={dialog.intent} todo={dialog.todo} returnFocus={dialog.trigger} fallbackFocus={() => root.current} onNavigate={onNavigate}
      onOpenTask={id => setDialog(current => current === dialog ? { task: id, trigger: dialog.trigger } : current)}
      onClose={() => setDialog(current => current === dialog ? undefined : current)} />;
  const runMove = (task: BoardCard, move: BoardMove, target: ColumnId, trigger: HTMLElement) => {
    if (!dropFor(columnOf(task, todo), target, rightsFor(task), stageOf(task))) return;
    setMoveStatus('');
    const taskId = task.taskId ?? '';
    const stage = target === 'todo' ? STAGE_TODO : 0;
    if (move === 'give') giveAsk.ask(giveTaskOf(board, task));
    if (move === 'take-back') setDialog({ task: task.id, intent: target === 'todo' ? 'take-back-todo' : 'take-back', trigger });
    // ADR-0163 Amendment A: asked in the details, where the claim revision is read and the person presses the button.
    if (move === 'mark-done' || move === 'send-to-review') setDialog({ task: task.id, intent: move, trigger });
    if (move === 'stage') void sendEdit({ change: { taskId, stage } });
    if (move === 'reopen') void sendEdit({ reopen: { taskId, stage } });
    if (move === 'return' || move === 'accept') {
      setLaneTab('col:review');
      const then = move === 'return' && target === 'todo' ? toTodo(task) : undefined;
      setReviewMove(previous => ({ task: task.id, ask: { decision: move, n: (previous?.ask.n ?? 0) + 1, ...(then ? { then } : {}) } }));
    }
  };
  const finishDrag = (source: BoardCard, target: BoardDrop, trigger: HTMLElement) => {
    const task = tasks.find(current => current.id === source.id);
    if (!task || activeQuery.group !== 'column') return;
    const move = columnOf(task, todo) === columnOf(source, todo) && moveFor(task, target);
    if (!move) {
      setMoveStatus(t('board-drop-refused', { target: t(`board-col-${target.column}`) }));
      return;
    }
    if (move !== 'place') { runMove(task, move, target.column, trigger.isConnected ? trigger : root.current ?? trigger); return; }
    if (target.tab) return;
    const queue = queueOf(task);
    const position = (id: string) => { const at = queue.findIndex(item => item.id === id); return at < 0 ? undefined : at; };
    const from = position(task.id);
    const to = target.before !== undefined ? position(target.before)
      : target.after !== undefined ? (position(target.after) ?? -1) + 1 : undefined;
    if (from === undefined || to === undefined || to === from || to === from + 1) return;
    void place(task, beforeAt(queue, to));
  };
  const drag = useBoardDrag(root, {
    moveFor, useTab: column => setLaneTab(`col:${column}`), finish: finishDrag,
  }, `${board.projectId}:${board.writer?.id ?? ''}:${JSON.stringify(activeQuery)}`);
  // t-4357: with the second area holding the filter, Add task is its head's (the frame's one primary action), which asks for this dialog.
  const ask = useAddTaskAsk(queryKey);
  const adds = editable && !!api?.edit;
  // ADR-0163: To do is the hub's (`board.stage.v1`): its column adds there.
  const addTodo = adds && api?.stage ? (trigger: HTMLElement) => setDialog({ todo: true, trigger }) : undefined;
  useEffect(() => {
    if (!ask || !adds) return;
    takeAddTask();
    setDialog({ trigger: ask.trigger });
  }, [ask, adds]);
  // t-10886: the palette asked for a task by its number: its details open over the columns, as a click on its card opens them, and the
  // keyboard goes back to that card (or the board) when they close.
  const openAsk = useOpenTaskAsk(queryKey);
  const opens = !!api && (!!api.read || (board.shared && !!api.edit));
  useEffect(() => {
    if (!openAsk) return;
    takeOpenTask();
    const task = board.tasks.find(x => x.id === openAsk.task);
    const at = root.current;
    if (!task || !opens || !at) return;
    const card = [...at.querySelectorAll<HTMLElement>('[data-task-select]')].find(button => button.dataset.taskSelect === task.id);
    setDialog({ task: task.id, trigger: card ?? at });
  }, [openAsk, opens, board.tasks]);
  const add = (!shared || ownAdd) && adds && <Button variant="primary" size="sm" onClick={event => setDialog({ trigger: event.currentTarget })}>
    <Icon name="plus" className="size-4" />{t('board-task-add')}
  </Button>;
  const lookup = api?.byId && api.read && <Button onClick={event => setDialog({ lookup: true, trigger: event.currentTarget })}>{t('board-task-find')}</Button>;
  if (board.tasks.length === 0) return <div ref={root} tabIndex={-1} className="grid min-h-0 flex-1 place-content-center bg-surface-0 p-3">
    <BoardLateEdits projectId={board.projectId} />
    <EmptyState icon="board" title={t('board-view-empty-title')} line={emptyLine(board)} action={add || lookup} />
    {activeDialog}
  </div>;
  const matching = lanes.reduce((n, l) => n + l.total, 0);
  const columns = activeQuery.group === 'column' ? lanes.length : 0;
  const tabbed = columns > 1 && (narrow || needsTabs);
  // t-11729: a column starts folded only while the whole board has nothing in it (not because a filter hides its cards), and To do, whose
  // head adds a task, never does; a phone-narrow window keeps its own layout, without folds or widths.
  const framed = !narrow;
  const used = new Set(tasks.map(task => columnOf(task, todo)));
  // t-16326: Blocked and Done start as strips too, so the columns where work moves have the room. Not while the person looks for a task
  // (a filter, or a parent just opened). Neither can hide a card that waits for them: nobody holds an open or a done task.
  const foldsAtFirst = (lane: Lane) => lane.by === 'column' && lane.column !== 'todo' && (!used.has(lane.column)
    || (lane.column === 'blocked' || lane.column === 'done') && !filtering(activeQuery) && !lane.cards.some(card => card.id === reveal?.id));
  const tabLane = tabbed ? lanes.find(lane => lane.id === laneTab) ?? lanes.find(lane => lane.total > 0) ?? lanes[0] : undefined;
  const tabId = (lane: Lane) => `${headingPrefix}-tab-${lane.id}`;
  const panelId = `${headingPrefix}-panel`;
  return (
    <div ref={frame} tabIndex={-1} className="@container flex min-h-0 flex-1 flex-col" data-board-frame=""
      onPointerDown={event => {
        if (columns === 0 || !(event.target instanceof Element)) return;
        const card = event.target.closest<HTMLElement>('[data-task-id]');
        const task = card && tasks.find(item => item.id === card.dataset.taskId);
        if (card && task && !event.target.closest('[data-review-choose]')) { setMoveStatus(''); drag.start(event, task, card, plainProse(task.title, TITLE_MAX)); }
      }}
      onClickCapture={event => { if (drag.ignoreClick.current) { event.preventDefault(); event.stopPropagation(); } }}>
      <BoardTools add={<>{tools}{add}</>} order={order} query={activeQuery} onChange={changeQuery} shown={matching} tasks={tasks} groups={groups} colours={colours} side={!!shared} />
      <BoardLateEdits projectId={board.projectId} />
      {onOpenFlow && <BoardFlowLine flowKey={flowKeyOf(board)} tasks={board.tasks} onOpen={onOpenFlow} />}
      {tabLane && matching > 0 && <LaneTabs lanes={lanes} chosen={tabLane.id} idOf={tabId} panel={panelId} onChoose={id => { setReviewMove(undefined); setLaneTab(id); }} />}
      {moveStatus && <p role="status" className="m-0 px-3 text-caption text-muted">{moveStatus}</p>}
      {matching === 0 ? <div data-board-none="" className="grid min-h-0 flex-1 place-content-center bg-surface-0 p-3">
        <EmptyState icon="search" title={t('board-filter-none-title')} line={t('board-filter-none-hint')}
          action={<Button onClick={() => changeQuery(unfiltered(activeQuery))}>{t('board-filter-clear')}</Button>} />
      </div> : <div data-board-lanes="" ref={tabLane ? undefined : setRowEl} onScroll={tabLane ? undefined : measureRow}
        data-fade-start={!tabLane && rowEdges.start ? '' : undefined} data-fade-end={!tabLane && rowEdges.end ? '' : undefined} className={tabLane
        // t-5499: the lanes fill the board and never scroll it; each lane's cards scroll by themselves. ADR-0163: columns, like agents' or
        // machines' lanes, are one row as tall as the board that scrolls sideways when they do not fit; a tab shows one column.
        ? 'grid min-h-0 flex-1 auto-rows-[minmax(0,1fr)] grid-cols-1 gap-3 overflow-hidden bg-surface-0 p-3'
        : 'board-lane-row flex min-h-0 flex-1 gap-3 overflow-x-auto overflow-y-hidden overscroll-x-contain bg-surface-0 p-3'}>
        {(tabLane ? [tabLane] : lanes).map((lane, i) => {
          const headId = `${headingPrefix}-${i}`;
          const pref = lanePrefs[lane.id];
          const dropping = drag.view?.allowed && lane.by === 'column' && drag.view.target?.column === lane.column ? 'ring-2 ring-accent' : '';
          // t-11729: a folded lane (the person's fold, or an empty column nobody unfolded) is a strip with its name and count; it still
          // takes a dropped card (its `data-column`). A phone's tab is never folded.
          if (!tabLane && framed && isFolded(pref, foldsAtFirst(lane))) {
            const look = laneLook(lane);
            return <section key={lane.id} aria-label={visible(laneName(lane))} data-lane-frame="" data-folded=""
              data-column={lane.by === 'column' ? lane.column : undefined}
              data-lane={lane.by === 'agent' ? lane.agent || (lane.unseen ? '?' : '-') : lane.by === 'machine' ? lane.machine.id || (lane.unseen ? '?' : '-') : undefined}
              style={laneStyle(true, undefined)} className={`kit-tone-${look.tone} flex min-h-0 flex-col rounded-m border border-edge ${dropping}`}>
              <FoldedLane name={visible(laneName(lane))} count={lane.total} icon={look.icon} tone={look.tone} onUnfold={() => setLanePref(lane.id, { ...pref, fold: false })} />
            </section>;
          }
          return (
            <section key={lane.id} aria-labelledby={tabLane ? tabId(lane) : headId} role={tabLane ? 'tabpanel' : undefined} id={tabLane ? panelId : undefined}
              onKeyDown={lane === reviewLane ? batch.onKeyDown : undefined}
              data-column={lane.by === 'column' ? lane.column : undefined} data-lane-frame={tabLane || !framed ? undefined : ''}
              data-lane={lane.by === 'agent' ? lane.agent || (lane.unseen ? '?' : '-') : lane.by === 'machine' ? lane.machine.id || (lane.unseen ? '?' : '-') : undefined}
              style={tabLane || !framed ? undefined : laneStyle(false, pref?.width)}
              className={`kit-tone-${laneLook(lane).tone} flex min-h-0 ${tabLane ? 'min-w-0' : 'relative min-w-[var(--board-column-min)]'} flex-col gap-2 rounded-m border border-edge p-2 ${!tabLane && !framed ? 'flex-[1_0_16rem]' : ''} ${dropping}`}>
              {!tabLane && <LaneHead lane={lane} id={headId} colours={colours} onAdd={lane.by === 'column' && lane.column === 'todo' ? addTodo : undefined}
                action={lane === reviewLane ? batch.head : undefined} onFold={framed ? () => setLanePref(lane.id, { ...pref, fold: true }) : undefined} />}
              {!tabLane && framed && <LaneEdge name={visible(laneName(lane))} width={pref?.width} onWidth={(width) => setLanePref(lane.id, { ...pref, width })} />}
              {tabLane && lane === reviewLane && batch.head && <div className="flex justify-end">{batch.head}</div>}
              {/* A phone's tabs draw no head: the To do tab's panel has the add at its top. */}
              {tabLane && lane.by === 'column' && lane.column === 'todo' && addTodo && <AddToTodo onAdd={addTodo} row />}
              {lane.by === 'column' && lane.column === 'done' && board.shared && !board.frozen && api?.edit && <ArchiveDone projectId={board.projectId} ids={archivableDone(board.tasks)} edit={api.edit} />}
              <div data-lane-scroll="" className="-mx-1 grid min-h-0 flex-1 content-start gap-2 overflow-y-auto overscroll-y-contain px-1 py-0.5">
              {lane.total === 0 && lane.by === 'column' ? <p className="m-0 rounded-s border border-dashed border-line px-3 py-4 text-center text-caption text-muted">{t(`board-col-${lane.column}-empty`)}</p> : <ul className="m-0 grid list-none gap-2 p-0">
                {lane.cards.map((task) => {
                  const moveRights = rightsFor(task);
                  const queue = moveRights.place && task.status === 'open' ? queueOf(task) : [];
                  const found = queue.findIndex(item => item.id === task.id);
                  const position = found < 0 ? undefined : found;
                  const target = drag.view?.allowed === 'place' ? drag.view.target : undefined;
                  return <Card key={task.id} task={task} at={columnOf(task, todo)} projectId={board.projectId} writer={board.writer?.id} writerName={board.writer?.name} flowKey={flowKeyOf(board)} frozen={board.frozen} onNavigate={onNavigate} column={lane.by !== 'column'}
                  now={now} stale={taskIsStale(task, now)} choose={batch.chooseFor(task.id)} statusOf={statusOf}
                  onDetails={task.taskId && !task.taskId.startsWith('local:') && api && (api.read || (board.shared && api.edit))
                    ? trigger => setDialog({ task: task.id, trigger }) : undefined}
                  onGiveBack={moveRights.stage && !api?.away && blockedByFlow(task) ? () => {
                    // A flow block can already have the To do stage. Sending it again clears the block.
                    setMoveStatus('');
                    void sendEdit({ change: { taskId: task.taskId, stage: STAGE_TODO } });
                  } : undefined}
                  moveRights={moveRights} onMove={(move, target, trigger) => runMove(task, move, target, trigger)}
                  up={position !== undefined && position > 0 ? () => { void place(task, beforeAt(queue, position - 1)); } : undefined}
                  down={position !== undefined && position < queue.length - 1 ? () => { void place(task, beforeAt(queue, position + 2)); } : undefined}
                  reviewAsk={reviewMove?.task === task.id ? reviewMove.ask : undefined}
                  dragging={drag.view?.id === task.id} dropEdge={target?.before === task.id ? 'before' : target?.after === task.id ? 'after' : undefined}
                  selected={task.id === selected} onSelect={() => setSelected(task.id)} onParent={focusParent} colours={colours}
                  give={moveRights.give && task.status === 'open' && columnOf(task, todo) !== 'blocked' ? board : undefined} review={!board.writer && board.reviewEnabled} />;
                })}
              </ul>}
              {lane.total > lane.cards.length && <button type="button" className="kit-btn kit-btn--ghost kit-btn--sm" onClick={() => setShown({ ...shown, [lane.id]: (shown[lane.id] ?? COLUMN_PAGE) + COLUMN_PAGE })}>
                {t('board-show-more', { count: lane.cards.length, total: lane.total })}
              </button>}
              </div>
            </section>
          );
        })}
      </div>}
      {batch.bar}
      {batch.dialog}
      {activeDialog}
      {drag.view && <div aria-hidden data-board-drag-ghost className="kit-card pointer-events-none fixed z-50 max-w-64 border-line bg-surface-raised p-2 text-sm text-strong shadow-lg"
        style={{ left: drag.view.at.x + 12, top: drag.view.at.y + 12 }} dir="auto">{drag.view.title}</div>}
    </div>
  );
}

/** t-5393: what an empty board says. A board that is not shared (the project is on one machine, ADR-0039, or it is a machine's own
 *  Review board) is written on that machine, not here: it says whose agents add its tasks and to ask one of them, instead of a hint
 *  that leaves a person nothing to do. The machine is the board's writer, else the one machine its folders are on. */
function emptyLine(board: BoardModel): string {
  if (board.shared) return t('board-view-empty-hint');
  const machines = new Set(board.folders.map((f) => f.machine));
  const machine = board.writer?.name ?? (machines.size === 1 ? [...machines][0] : undefined);
  return machine ? t('board-view-empty-local', { machine: visible(machine) }) : t('board-view-empty-local-any');
}
