// t-15999: an agent's cards from the board, a view of its pane beside Terminal, Conversation, Files and Changes, and a dialog on a phone.
// What waits for the person's decision (the Board's own BoardReview, with its rules), what is in review with others, what it works on, what
// comes next for it and what it finished; with nothing open, the board's waiting cards it may be given. A title opens the card's details here, without leaving the agent.
import { useContext, useMemo, useRef, useState, type ReactNode } from 'react';
import { t } from '../i18n';
import type { AgentTileModel } from '../model';
import { agentTasks, type AgentTask, type AgentTasks as Model } from '../net/agentTasks';
import { waitsForReview, type BoardEditApi } from '../net/boardEdit';
import { waitingCards } from '../net/waitingCards';
import { giveAsk, useGiveSupport } from '../net/give';
import { agoShort, agoWords } from '../net/time';
import { visible } from '../net/hidden';
import { visibleText } from '../net/untrustedText';
import type { BoardModel } from '../net/view';
import { FlowCardStep, FlowRunLine } from '../flows/FlowBoard';
import { flowKey } from '../flows/flowSource';
import { BoardReview } from './BoardReview';
import { BoardEditContext } from './boardContexts';
import { BoardTaskDialog } from './BoardTaskDetails';
import { belowAnotherDialog } from './dialogStack';
import { GiveContext } from './GiveTask';
import { Icon, type IconName } from './Icon';
import { Button, EmptyState, ListGroup, Tag, type Tone } from './kit';
import * as Dialog from './kit/Dialog';
import { WaitingCards } from './WaitingCards';
import { useDecides } from './taskDecides';
import { TaskNumber, taskNumberOf } from './TaskNumber';
import { TaskRefContext } from './TaskRef';

const DONE_PAGE = 5;
const OFFERS = 6;
const titleOf = (title: string) => visibleText(title).trim() || t('board-task-untitled');

/** What the board lets this window read of a card: the hub's board, or the machine that keeps it. */
function useBoardApi(board: BoardModel | undefined): BoardEditApi | undefined {
  const editing = useContext(BoardEditContext);
  const writer = board?.writer?.id;
  return useMemo(() => {
    const api = writer ? editing?.machine?.(writer) : editing;
    // A machine's own board: read there, and only the person's Mark done and Send to review, as on the Board (t-6381, t-6432).
    return writer && api ? { ...(api.read ? { read: api.read } : {}), ...(api.finish ? { finish: api.finish } : {}) } : api;
  }, [writer, editing]);
}

function Title({ entry: { board, task }, onOpen }: { entry: AgentTask; onOpen: (trigger: HTMLElement) => void }) {
  const api = useBoardApi(board);
  const find = useContext(TaskRefContext);
  const title = titleOf(task.title);
  const saved = !!task.taskId && !task.taskId.startsWith('local:');
  const here = saved && api && (api.read || (board.shared && api.edit));
  const number = taskNumberOf(task.taskId);
  const there = !here && number ? find?.(number, board.projectId) : undefined;
  if (!here && !there) return <span className="agent-task__title" dir="auto">{title}</span>;
  return <button type="button" className="agent-task__title agent-task__open" dir="auto" data-agent-task-open="" onClick={(e) => { if (there) there.open(); else onOpen(e.currentTarget); }}>{title}</button>;
}

function Row({ entry, icon, tone, project, note, children, onOpen }: {
  entry: AgentTask; icon: IconName; tone: Tone; project?: boolean; note?: ReactNode; children?: ReactNode; onOpen: (trigger: HTMLElement) => void;
}) {
  const { board, task } = entry;
  const number = taskNumberOf(task.taskId);
  return <li className="agent-task" data-agent-task={task.taskId ?? task.id}>
    <span aria-hidden className={`kit-chip kit-tone-${tone}`}><Icon name={icon} className="size-4" /></span>
    <div className="agent-task__body">
      <div className="agent-task__line"><Title entry={entry} onOpen={onOpen} />{number && <TaskNumber id={number} />}</div>
      {(note || project) && <p className="agent-task__facts">{note}{project && <span className="inline-flex min-w-0 items-center gap-1"><Icon name="folder" className="size-3 flex-none" /><bdi className="truncate">{visible(board.project)}</bdi></span>}</p>}
      {children}
    </div>
  </li>;
}

/** The card's decision, right here: read the report, then Accept or Return, under the Board's rules. */
function Decide({ entry: { board, task } }: { entry: AgentTask }) {
  const editing = useContext(BoardEditContext);
  const writer = board.writer?.id;
  const api = writer ? editing?.machine?.(writer) : editing;
  const taskId = task.taskId;
  if (!task.review || !taskId) return null;
  const waits = waitsForReview(task.fields, api);
  const read = api?.read;
  const statusOf = (id: string) => board.tasks.find((x) => x.taskId === id)?.status;
  const blockedBy = waits && read ? async () => (await read(board.projectId, taskId)).dependsOn?.find((id) => { const s = statusOf(id); return !!s && s !== 'done'; }) : undefined;
  return <BoardReview inline key={(task.review.reportRevision ?? task.review.revision).toString()} projectId={board.projectId} taskId={taskId} review={task.review}
    writer={writer} frozen={board.frozen} waits={waits} blockedBy={blockedBy} flowKey={flowKey(board)} flowRun={task.flowRun} />;
}

const FlowPart = ({ entry: { board, task } }: { entry: AgentTask }) => task.flowRun ? <>
  <FlowRunLine flowKey={flowKey(board)} run={task.flowRun} inReview={task.status === 'review' && !task.review?.reviews} ownerId={task.ownerId} />
  <FlowCardStep flowKey={flowKey(board)} run={task.flowRun} />
</> : null;

/** The board's waiting cards this agent may be given, those marked To do first; Give opens the ordinary dialog at its question. */
function Offers({ agent, boards }: { agent: AgentTileModel; boards: readonly BoardModel[] }) {
  const give = useContext(GiveContext);
  useGiveSupport();
  const [all, setAll] = useState(false);
  const givable = new Map((give?.tasksFor?.(agent, 500) ?? []).map((x) => [x.key, x] as const));
  const cards = boards.flatMap(waitingCards).filter((task) => givable.has(task.id));
  const shown = all ? cards : cards.slice(0, OFFERS);
  return <>
    <EmptyState icon="board" title={t('agent-tasks-empty-title')} line={t(cards.length ? 'agent-tasks-empty-give' : 'agent-tasks-empty-none')} />
    {cards.length > 0 && <section aria-label={t('agent-tasks-offers')} data-agent-tasks="offers">
      <ListGroup label={t('agent-tasks-offers')} count={cards.length} />
      <WaitingCards cards={shown} action={(task, title) => <Button size="sm" variant="secondary" aria-label={t('agent-tasks-give-label', { title })}
        onClick={() => giveAsk.ask(givable.get(task.id)!)}>{t('agent-tasks-give')}</Button>} />
      {cards.length > shown.length && <Button size="sm" variant="ghost" onClick={() => setAll(true)}>{t('agent-tasks-show-all', { count: cards.length })}</Button>}
    </section>}
  </>;
}

function Opened({ entry, trigger, onOpen, onClose }: { entry: AgentTask; trigger: HTMLElement; onOpen: (id: string) => void; onClose: () => void }) {
  const live = useBoardApi(entry.board);
  // The link may go while the card is open: it keeps what it was opened with, as the Board's dialog does.
  const kept = useRef(live);
  if (live) kept.current = live;
  return kept.current ? <BoardTaskDialog board={entry.board} task={entry.task} api={kept.current} returnFocus={trigger} onOpenTask={onOpen} onClose={onClose} /> : null;
}

export function AgentTasks({ agent, boards, now }: { agent: AgentTileModel; boards: readonly BoardModel[]; now: number }) {
  const decides = useDecides();
  const model: Model = useMemo(() => agentTasks(boards, agent, decides), [boards, agent, decides]);
  const [opened, setOpened] = useState<{ id: string; projectId: string; writer?: string; trigger: HTMLElement }>();
  const [doneShown, setDoneShown] = useState(DONE_PAGE);
  const open = ({ board, task }: AgentTask) => (trigger: HTMLElement) => setOpened({ id: task.id, projectId: board.projectId, writer: board.writer?.id, trigger });
  const board = opened && boards.find((b) => b.projectId === opened.projectId && b.writer?.id === opened.writer);
  const task = board?.tasks.find((x) => x.id === opened?.id);
  const several = new Set([...model.now, ...model.next, ...model.review, ...model.judged, ...model.done].map((e) => e.board.projectId)).size > 1;
  const group = (id: string, label: string, entries: readonly AgentTask[], row: (entry: AgentTask) => ReactNode, more?: ReactNode) => entries.length > 0 &&
    <section aria-label={label} data-agent-tasks={id}><ListGroup label={label} count={entries.length} tone={id === 'review' ? 'needs' : undefined} /><ul className="agent-tasks__list">{row && entries.slice(0, id === 'done' ? doneShown : undefined).map(row)}</ul>{more}</section>;
  const since = (at: number | undefined) => at ? <span className="inline-flex items-center gap-1" title={t('agent-tasks-taken', { ago: now - at < 60_000 ? t('agent-tasks-just-now') : agoWords(at, now) })}><Icon name="clock" className="size-3" />{now - at < 60_000 ? t('agent-tasks-just-now') : agoShort(at, now)}</span> : null;
  const why = new Map(model.next.map((e) => [e.task.id, e.why]));
  return <div className="agent-tasks" data-agent-tasks-view="">
    {group('review', t('agent-tasks-review'), model.review, (e) => <Row key={e.task.id} entry={e} icon="files" tone="accent" project={several} onOpen={open(e)}><FlowPart entry={e} /><Decide entry={e} /></Row>)}
    {group('judged', t('agent-tasks-judged'), model.judged, (e) => <Row key={e.task.id} entry={e} icon="files" tone="plain" project={several} onOpen={open(e)}><FlowPart entry={e} /><Decide entry={e} /></Row>)}
    {group('now', t('agent-tasks-now'), model.now, (e) => <Row key={e.task.id} entry={e} icon="play" tone="working" project={several} note={since(e.task.claimAt)} onOpen={open(e)}><FlowPart entry={e} /></Row>)}
    {group('next', t('agent-tasks-next'), model.next, (e) => <Row key={e.task.id} entry={e} icon="step" tone="plain" project={several} note={<span>{t(`agent-tasks-next-${why.get(e.task.id) ?? 'given'}`)}</span>} onOpen={open(e)}><FlowPart entry={e} /></Row>)}
    {model.open === 0 && <Offers agent={agent} boards={boards} />}
    {group('done', t('agent-tasks-done'), model.done, (e) => <Row key={e.task.id} entry={e} icon="check" tone="finished" project={several} onOpen={open(e)}
      note={e.task.review?.state === 'accepted' ? <Tag>{t('agent-tasks-accepted')}</Tag> : undefined} />,
    model.done.length > doneShown && <Button size="sm" variant="ghost" onClick={() => setDoneShown(model.done.length)}>{t('agent-tasks-show-all', { count: model.done.length })}</Button>)}
    {opened && board && task && <Opened key={task.id} entry={{ board, task }} trigger={opened.trigger} onOpen={(id) => setOpened({ ...opened, id })} onClose={() => setOpened(undefined)} />}
  </div>;
}

/** The same on a phone, over the agent's screen. */
export function AgentTasksDialog({ onClose, ...view }: { agent: AgentTileModel; boards: readonly BoardModel[]; now: number; onClose: () => void }) {
  const content = useRef<HTMLDivElement>(null);
  return <Dialog.Root open onOpenChange={(open) => { if (!open) onClose(); }}>
    <Dialog.Portal>
      <Dialog.Overlay className="fixed inset-0 z-40 bg-surface-0/70 backdrop-blur-sm" />
      <Dialog.Content ref={content} aria-describedby={undefined} data-agent-tasks-dialog="" onEscapeKeyDown={(e) => { if (belowAnotherDialog(content.current)) e.preventDefault(); }} onKeyDown={(e) => { if (!e.ctrlKey && !e.metaKey && !e.altKey && e.key.length === 1) e.stopPropagation(); }}
        className="fixed inset-2 z-50 flex flex-col overflow-hidden rounded-l border border-line bg-surface-1 shadow-card">
        <header className="flex flex-none items-center justify-between gap-3 border-b border-edge px-4 py-2.5">
          <Dialog.Title className="m-0 min-w-0 truncate text-base font-semibold tracking-normal text-ink normal-case">{t('agent-tasks-title', { name: visible(view.agent.name) })}</Dialog.Title>
          <Dialog.Close className="button">{t('diff-close')}</Dialog.Close>
        </header>
        <AgentTasks {...view} />
      </Dialog.Content>
    </Dialog.Portal>
  </Dialog.Root>;
}
