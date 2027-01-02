import * as Dialog from '@radix-ui/react-dialog';
import { useKeyboardRoom } from './useKeyboardRoom';
import { TaskRefText } from './TaskRef';
import { createContext, useContext, useEffect, useLayoutEffect, useRef, useState, useSyncExternalStore, type FormEvent, type ReactNode } from 'react';
import { agora } from '../gen/agora.js';
import { t } from '../i18n';
import { mayHaveHappened } from '../net/errorText';
import { boardEditError, boardProblem, boardText, PRIORITIES, type BoardProblem, priorityKey, type BoardEditApi, type ClaimRevision, type FinishTarget } from '../net/boardEdit';
import { newRequestKey } from '../net/requestKey';
import { giveAsk, giveCandidates, giveTaskOf } from '../net/give';
import { hasHidden, visible } from '../net/hidden';
import { visibleText } from '../net/untrustedText';
import { takeBackRoute } from '../flows/flowRead';
import { loopPhrase, stepSentence } from '../flows/flow';
import { flowKey, flowOfRun, useProjectFlow } from '../flows/flowSource';
import { duplicateFlowStop, flowHistoryLine } from '../flows/flowHistory';
import { TaskFlowSection } from '../flows/FlowBoard';
import { hubNow } from '../net/hubClock';
import { when } from '../net/time';
import { boardKey, type BoardModel, type BoardTaskModel } from '../net/view';
import { backlog } from './boardChores';
import { columnOf, STAGE_TODO } from './boardColumns';
import { belowAnotherDialog, useEscapeFromFirstPaint } from './dialogStack';
import { canReplaceOn, GiveContext } from './GiveTask';
import { Icon } from './Icon';
import { AgentAvatar, Button, Callout, RoleBadge, StatusPill, Tag } from './kit';
import { useLeavingDraft, useWindowDraft } from './useWindowDraft';
import { draftBusy, draftMoved, draftsCleared, keepDraft, keptDraft, takeKeptDraft } from '../net/reloadDrafts';
import { StateAvatar } from './StateAvatar';
import { shownState } from './StateBadge';
import { restoreDialogFocus } from './kit/dialogFocus';
import { useAgentRoles } from './useAgentRole';
import { useFormerLeader } from './useFormerLeader';
import { AgentMenuContext } from './agentMenu';
import { RouteAdviceSection } from './ProjectQuotaView';
import { CheckpointSection } from './TaskCheckpoint';
import { leaderOfLine } from '../net/taskTransfer';
import { useQuotaViewAccess } from '../net/quotaView';
import { TaskNumber, taskNumberOf } from './TaskNumber';

/** t-4142: the agent that holds a claimed or waiting card, when one click can open it: shown to this person, on a machine that is online,
 *  and the agent the card's context names (an anchored card may name another). */
export const openableHolder = (task: BoardTaskModel): string | undefined =>
  (task.status === 'claimed' || task.status === 'review') && task.ownerId && !task.ownerHidden && task.context?.online
    && task.context.agentId === task.ownerId ? task.ownerId : undefined;

/** The details' "Held by" row: who holds the card, how it is doing, and Open when that is one click away. */
function Holder({ task, onOpened }: { task: BoardTaskModel; onOpened: () => void }) {
  const open = useContext(AgentMenuContext).open;
  const roles = useAgentRoles();
  if (task.status !== 'claimed' && task.status !== 'review') return null;
  if (!task.owner && !task.ownerHidden) return null;
  const id = open && openableHolder(task);
  const role = task.ownerId ? roles.get(task.ownerId) : undefined;
  const name = task.owner ? visible(task.owner) : t('board-owner-elsewhere');
  // t-19180: as its card says it, so a holder whose machine is offline is not "Working".
  const held = task.ownerState && shownState({ ...task.ownerTile, state: task.ownerState });
  return <section data-task-holder="" className="flex min-w-0 flex-wrap items-center gap-2 rounded-m border border-edge bg-surface-1 px-3 py-2">
    <h3 className="m-0 text-sm font-semibold normal-case tracking-normal">{t('board-task-holder')}</h3>
    {/* The name is never cut: on a narrow window the state moves to the next line instead. */}
    <span className="flex min-w-0 flex-1 flex-wrap items-center gap-x-1.5 gap-y-1 text-sm">
      {task.ownerTile ? <StateAvatar agent={task.ownerTile} /> : task.ownerAvatar ? <AgentAvatar agentId={task.ownerId} {...task.ownerAvatar} size="s" /> : <Icon name="terminal" className="size-3.5 shrink-0 text-muted" />}
      <bdi className="min-w-0 wrap-anywhere">{name}</bdi>
      {task.owner && <RoleBadge {...role} />}
      {held && <StatusPill state={held.state} label={held.short ?? held.word} />}
    </span>
    {id && <Button size="sm" aria-label={t('board-card-open-holder-for', { agent: name })}
      onClick={() => { open?.(id); onOpened(); }}><Icon name="terminal" className="size-3.5" />{t('board-card-open-holder')}</Button>}
  </section>;
}

const STALE_MS = 30 * 60 * 1000;
export function taskIsStale(task: BoardTaskModel, now: number): boolean {
  if (task.status !== 'claimed') return false;
  if (task.ownerEnded) return true;
  if (!task.ownerSince) return false;
  const since = Math.max(task.ownerSince, task.claimAt ?? 0);
  return now - since >= STALE_MS && (task.ownerReportedState === 'needs-you'
    || (task.ownerState === 'idle' || task.ownerState === 'finished') && !task.held?.length);
}

type Detail = agora.v1.TaskReadResult.$Properties;

/** F518905: whether the task editor's save is on its way, told to its dialog, which then does not close by Escape or a click outside. */
const EditorSaving = createContext<((on: boolean) => void) | undefined>(undefined);

// F518905: a save the person left by Cancel while it was on its way, that then failed: said on the board until dismissed. The drafts'
// forgetting (sign-out, Lock) leaves the next person none of them.
type LateEdit = { id: number; era: number; projectId: string; title: string; created: boolean; problem: BoardProblem };
let lateEdits: readonly LateEdit[] = [];
let lateId = 0;
const lateListeners = new Set<() => void>();
const lateChanged = (next: readonly LateEdit[]) => { lateEdits = next; lateListeners.forEach(l => l()); };
function noteLateEdit(edit: Omit<LateEdit, 'id' | 'era'>) { lateChanged([...lateEdits, { ...edit, id: ++lateId, era: draftsCleared() }].slice(-5)); }
const subscribeLate = (l: () => void) => { lateListeners.add(l); return () => { lateListeners.delete(l); }; };

export function BoardLateEdits({ projectId }: { projectId: string }) {
  const all = useSyncExternalStore(subscribeLate, () => lateEdits, () => lateEdits);
  const mine = all.filter(e => e.projectId === projectId && e.era === draftsCleared());
  if (mine.length === 0) return null;
  return <div className="grid gap-2 px-3 pt-3" data-board-late-edits="">
    {mine.map(e => <Callout key={e.id} tone="danger" icon="warn"
      title={t(e.created ? 'board-task-late-add' : 'board-task-late-save', { title: visible(e.title).trim() || t('board-task-untitled') })}
      actions={<Button size="sm" onClick={() => lateChanged(lateEdits.filter(x => x.id !== e.id))}>{t('board-task-late-dismiss')}</Button>}>
      {boardText(e.problem)}
    </Callout>)}
  </div>;
}
type Draft = { title: string; detail: string; priority: agora.v1.TaskPriority; labels: string; dependsOn: string[] };
// Like a chat's, these words stay in this tab, over a page that goes away too (net/reloadDrafts.ts). Lock and sign-out clear them.
type TaskDraft = { original: Draft; value: Draft; uncertain: boolean; sent?: SentTask };
/** ADR-0208: the new task as it was last sent, and the key it went with. `lost`: it may have been made, so the key stays with it. */
type SentTask = { task: string; key: string; lost: boolean };
type NoteDraft = { key: string; text: string; uncertain: boolean };
// A later refusal cannot rule out an earlier save whose answer never came.
const uncertainSave = (error: unknown) => boardEditError(error) === 'board-task-answer-lost' || mayHaveHappened(error);
const taskDraftKey = (board: BoardModel, task?: BoardTaskModel, stage?: number) =>
  JSON.stringify(['task-editor', boardKey(board), task?.taskId, stage]);
const sameFields = (a: Draft, b: Draft) => a.title === b.title && a.detail === b.detail && a.priority === b.priority && a.labels === b.labels;
const isDraft = (d: Draft | undefined) => !!d && typeof d.title === 'string' && typeof d.detail === 'string' && typeof d.labels === 'string'
  && typeof d.priority === 'number' && Array.isArray(d.dependsOn);
const fieldsOf = (task?: BoardTaskModel, detail?: Detail): Draft => ({
  title: task?.title ?? '', detail: detail?.detail ?? '', priority: task?.fields?.priority ?? 0,
  labels: task?.fields?.labels?.join('\n') ?? '', dependsOn: [],
});
/** The words left in a task's form, unless the task says the same by now (an edit whose answer never came was saved after all). */
const leftDraft = (key: string, now: Draft): TaskDraft | undefined => {
  const kept = keptDraft(key) as TaskDraft | undefined;
  return kept && isDraft(kept.value) && isDraft(kept.original) && (!sameFields(kept.value, now) || kept.value.dependsOn.length > 0) ? kept : undefined;
};
const byteLength = (text: string) => new TextEncoder().encode(text).length;

function TaskEditor({ board, task, detail, stage, onDone, onCancel, edit, paused, pausedArgs }: {
  board: BoardModel;
  task?: BoardTaskModel;
  /** A new task's stage (`TaskStage`): To do from its column's add; absent, the Backlog. */
  stage?: number;
  detail?: Detail;
  onDone: () => void;
  onCancel: () => void;
  edit: NonNullable<BoardEditApi['edit']>;
  /** F518994: why it cannot be saved now (the link is away, or the task was deleted meanwhile); what is typed stays and can be copied. */
  paused?: string;
  pausedArgs?: Record<string, string>;
}) {
  const key = taskDraftKey(board, task, stage);
  const [initial] = useState<Draft>(() => fieldsOf(task, detail));
  const [restored, restore] = useState(() => leftDraft(key, initial));
  const [draft, setDraft] = useState(restored?.value ?? initial);
  const changed = !!restored && !sameFields(restored.original, initial);
  const uncertain = useRef(restored?.uncertain ?? false);
  const sent = useRef(restored?.sent);
  const forget = useRef(false);
  const [problem, setProblem] = useState<BoardProblem>('');
  const [pending, setPending] = useState(false);
  const busy = useRef(false);
  const genRef = useRef(0);
  const saving = useContext(EditorSaving);
  useEffect(() => { saving?.(pending); }, [saving, pending]);
  useEffect(() => () => saving?.(false), [saving]);
  const era = useRef(draftsCleared());
  useEffect(() => { keepDraft(key, undefined); }, [key]);
  const edited = !sameFields(draft, initial) || draft.dependsOn.length > 0;
  const words = (): TaskDraft => ({ original: restored?.original ?? initial, value: draft, uncertain: uncertain.current, sent: sent.current });
  useLeavingDraft(key, (leaving) => {
    // On its way: the page may never hear the answer, so it comes back as one that may have been saved, under the same request key.
    if (busy.current) return leaving ? { ...words(), uncertain: true, ...(sent.current && { sent: { ...sent.current, lost: true } }) } : draftBusy;
    return forget.current || !edited ? undefined : words();
  });
  useWindowDraft(key, () => (forget.current || !edited ? undefined : { key, value: words() }));
  useEffect(() => {
    genRef.current++;
    busy.current = false;
    setPending(false);
    setProblem('');
    return () => { genRef.current++; busy.current = false; };
  }, [board.projectId, task?.taskId]);
  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (busy.current || paused || changed) return;
    const { title, detail: body, priority, dependsOn } = draft;
    const labels = draft.labels.split('\n').map(label => label.trim()).filter(Boolean);
    if (!title.trim() || byteLength(title) > 512) { setProblem('board-task-title-limit'); return; }
    if (byteLength(body) > 16 * 1024) { setProblem('board-task-detail-limit'); return; }
    if (labels.length > 8 || labels.some(label => byteLength(label) > 32 || hasHidden(label) || /\p{Cc}/u.test(label))) {
      setProblem('board-task-labels-limit'); return;
    }
    if (dependsOn.length > 32) { setProblem('board-task-dependencies-limit'); return; }
    const gen = genRef.current;
    forget.current = true;
    busy.current = true;
    setPending(true);
    setProblem('');
    try {
      if (task?.taskId) {
        const originalLabels = task.fields?.labels ?? [];
        const changedLabels = labels.length !== originalLabels.length || labels.some((label, i) => originalLabels[i] !== label);
        const changes = {
          ...(title !== task.title ? { title } : {}),
          ...(body !== (detail?.detail ?? '') ? { detail: body } : {}),
          ...(priority !== (task.fields?.priority ?? 0) ? { priority } : {}),
          ...(changedLabels ? { setLabels: true, labels } : {}),
        };
        if (Object.keys(changes).length) await edit(board.projectId, { change: { taskId: task.taskId, ...changes } });
      } else {
        const create = { title, detail: body, priority, labels, dependsOn, ...(stage ? { stage } : {}) };
        const same = JSON.stringify(create);
        if (sent.current?.task !== same) sent.current = { task: same, key: newRequestKey(), lost: false };
        await edit(board.projectId, { create }, sent.current.key);
      }
      if (genRef.current !== gen) return;
      onDone();
    } catch (error) {
      if (genRef.current === gen) {
        forget.current = false;
        const lost = uncertainSave(error);
        uncertain.current ||= lost;
        if (sent.current && lost) sent.current.lost = true;
        // Refused, so nothing was made: the next press is a new request (an older machine gives a refusal again under its key).
        else if (!sent.current?.lost) sent.current = undefined;
        setProblem(boardProblem(error));
      }
      // F518905: left by Cancel while it was on its way: said on the board.
      else if (era.current === draftsCleared()) noteLateEdit({ projectId: board.projectId, title, created: !task?.taskId, problem: boardProblem(error) });
    } finally {
      if (genRef.current === gen) {
        busy.current = false;
        setPending(false);
        draftMoved();
      }
    }
  };
  const inputStyle = 'min-h-11 w-full rounded-s border border-input-line bg-input px-2 py-1 text-body';
  const labelStyle = 'grid min-w-0 content-start gap-1 text-sm font-medium';
  return <form className="grid gap-3" onSubmit={event => void submit(event)}>
    {restored && <div data-task-draft="" className="flex flex-wrap items-center gap-2 text-sm text-muted">
      <span role="status">{t(changed ? 'board-draft-changed' : uncertain.current ? 'board-draft-uncertain' : 'board-draft-unsaved')}</span>
      <Button size="sm" disabled={pending} onClick={() => { uncertain.current = false; sent.current = undefined; restore(undefined); setDraft(initial); setProblem(''); }}>{t('board-draft-undo')}</Button>
    </div>}
    <fieldset disabled={pending} className="m-0 grid min-w-0 gap-3 border-0 p-0">
      <label className={labelStyle}>{t('board-task-field-title')}
        <input required autoComplete="off" dir="auto" maxLength={512} value={draft.title} className={inputStyle}
          onChange={event => setDraft({ ...draft, title: event.target.value })} />
      </label>
      <label className={labelStyle}>{t('board-task-field-detail')}
        <textarea rows={5} dir="auto" maxLength={16 * 1024} value={draft.detail} className={inputStyle}
          onChange={event => setDraft({ ...draft, detail: event.target.value })} />
      </label>
      <div className="grid gap-3 sm:grid-cols-[minmax(0,1fr)_minmax(0,2fr)]">
        <label className={labelStyle}>{t('board-task-field-priority')}
          <select value={draft.priority} className={inputStyle}
            onChange={event => setDraft({ ...draft, priority: Number(event.target.value) })}>
            {PRIORITIES.map(priority => <option key={priority} value={priority}>{t(priorityKey(priority))}</option>)}
          </select>
        </label>
        <label className={labelStyle}>{t('board-task-field-labels')}
          <textarea rows={2} dir="auto" maxLength={263} value={draft.labels} className={inputStyle}
            onChange={event => setDraft({ ...draft, labels: event.target.value })} />
          <span className="text-caption font-normal text-muted">{t('board-task-labels-hint')}</span>
        </label>
      </div>
      {!task && board.tasks.some(item => item.taskId && item.status !== 'done') && <label className={labelStyle}>{t('board-task-field-dependencies')}
        <select multiple size={4} value={draft.dependsOn} className={inputStyle}
          onChange={event => setDraft({ ...draft, dependsOn: Array.from(event.target.selectedOptions, option => option.value) })}>
          {board.tasks.filter(item => item.taskId && item.status !== 'done').map(item =>
            <option key={item.id} value={item.taskId}>{visibleText(item.title)} · {visible(item.taskId ?? '')}</option>)}
        </select>
      </label>}
    </fieldset>
    {problem && <p className="m-0 text-sm text-danger" role="alert">{boardText(problem)}</p>}
    {paused && <p className="m-0 text-sm text-muted" role="status" data-board-editor-paused={paused}>{t(paused, pausedArgs)}</p>}
    <div className="flex flex-wrap justify-end gap-2">
      {/* F518905: Cancel stays the way out while a save is on its way; a failure then is said on the board. */}
      <Button onClick={() => { forget.current = true; onCancel(); }}>{t('give-cancel')}</Button>
      <Button type="submit" variant="primary" disabled={pending || !!paused || changed}>{t(task ? 'board-task-save' : 'board-task-add')}</Button>
    </div>
  </form>;
}

const HISTORY_KINDS = [
  'unknown', 'created', 'edited', 'claimed', 'dispatched', 'handed-off', 'released',
  'completed', 'accepted', 'returned', 'archived', 'restored', 'taken-back', 'dispatch-failed', 'checkpoint', 'transferred',
  'staged', 'reopened',
  // ADR-0163 Amendment A: a person's own move to Done or Review.
  'marked-done', 'sent-to-review',
  // ADR-0169 Amendment A (t-6269): a step the flow in force took on the task.
  'flow-step',
] as const;
/** The lines whose text may name a leader: a leader's hand-on (t-3205 S11b) and a leader's give (t-6239). */
const LEADER_LINES: ReadonlySet<string> = new Set(['transferred', 'dispatched']);

function historyLabel(kind: number, reason: number): string {
  const name = HISTORY_KINDS[kind] ?? 'unknown';
  if (name === 'dispatch-failed' || name === 'taken-back') {
    const R = agora.v1.DispatchFailureReason;
    switch (reason) {
      case R.DISPATCH_FAILURE_REASON_LEADER_CHANGED: return t('board-task-history-leader-changed');
      case R.DISPATCH_FAILURE_REASON_FLOW_STOPPED: return t('board-task-history-flow-stopped');
      case R.DISPATCH_FAILURE_REASON_EXPIRED: return t('board-task-history-expired');
      case R.DISPATCH_FAILURE_REASON_REFUSED: return t('board-task-history-refused');
      case R.DISPATCH_FAILURE_REASON_NOT_DELIVERED: return t('board-task-history-not-delivered');
    }
  }
  return t(`board-task-history-${name}`);
}

// The hub records one flow give as a dispatch and a step at the same instant. Keep the
// assignee with the step. Never fold a leader's note, a separate give or an unknown step.
type HistoryEntry = NonNullable<Detail['history']>[number];
function flowGive(dispatch?: HistoryEntry, step?: HistoryEntry): boolean {
  return !!dispatch && !!step && dispatch.kind === agora.v1.TaskHistoryKind.TASK_HISTORY_KIND_DISPATCHED
    && !dispatch.text && !dispatch.actorAgentId && !!dispatch.assigneeAgentId && !step.assigneeAgentId
    && dispatch.actorUserId === 'owner' && step.actorUserId === dispatch.actorUserId
    && Number(dispatch.atMs) > 0 && Number(dispatch.atMs) === Number(step.atMs)
    && !!step.actorAgentId?.startsWith('flow:') && flowHistoryLine(step)?.key === 'flow-word-given';
}

function History({ entries, nameOf, former, projectId }: {
  entries: NonNullable<Detail['history']>;
  /** The board's project: a task number in a line opens its task there (t-10886). */
  projectId: string;
  nameOf: (id: string) => string;
  /** t-6710: whether a leader a line names is no longer the team's leader. */
  former: (leader: string) => boolean;
}) {
  const now = hubNow();
  return <section className="grid gap-2">
    <h3 className="m-0 text-sm font-semibold normal-case tracking-normal">{t('board-task-history')}</h3>
    {entries.length === 0 ? <p className="m-0 text-sm text-muted">{t('board-task-history-empty')}</p> : <ol className="m-0 grid list-none gap-2 border-s border-line ps-3">
      {entries.map((entry, i) => {
        if (duplicateFlowStop(entries[i - 1], entry) || flowGive(entry, entries[i + 1])) return null;
        const flow = flowHistoryLine(entry);
        const check = flow?.key === 'flow-word-passed' || flow?.key === 'flow-word-failed';
        const actor = flow && entry.actorAgentId?.startsWith('flow:') ? entry.actorAgentId.slice(5)
          : entry.actorAgentId ? nameOf(entry.actorAgentId) : entry.actorUserId === 'owner' ? t('board-task-history-owner') : entry.actorUserId;
        const recipient = flowGive(entries[i - 1], entry) ? entries[i - 1]?.assigneeAgentId : entry.assigneeAgentId;
        const assignee = recipient && nameOf(recipient);
        // t-3205 S11b: a leader's hand-on names the leader in its text, and so does a leader's give (t-6239); shown by name, never as
        // the raw word.
        const leader = LEADER_LINES.has(HISTORY_KINDS[entry.kind ?? 0] ?? '') ? leaderOfLine(entry.text) : undefined;
        const at = Number(entry.atMs ?? 0);
        return <li key={i} className="grid min-w-0 gap-0.5 text-sm wrap-anywhere">
          <div className="flex flex-wrap items-baseline gap-x-2 gap-y-0.5">
            <strong>{flow ? <><span className="wrap-anywhere" data-flow-history-step={flow.stepId ? '' : undefined} title={check ? undefined : flow.stepId}>
              {check && flow.stepId ? t(flow.key === 'flow-word-passed' ? 'flow-history-passed' : 'flow-history-failed', { step: flow.stepId }) : t(flow.key)}
            </span>{flow.wentBack > 0 && <> {t('flow-word-went-back', { n: flow.wentBack })}</>}</>
              : historyLabel(entry.kind ?? 0, entry.reason ?? 0)}</strong>
            {actor && <bdi className="text-muted">{visible(actor)}</bdi>}
            {assignee && assignee !== actor && <bdi className="text-muted">{t('board-task-history-assignee', { agent: visible(assignee) })}</bdi>}
            {at > 0 && at < 8.64e15 && <time className="text-caption text-muted" dateTime={new Date(at).toISOString()}>{when(at, now)}</time>}
          </div>
          {/* History has no graph version. Its recorded action is safe to show, a step inferred from today's graph is not. */}
          {flow ? null
            : leader ? <p className="m-0 text-muted">{t('board-task-history-by-leader', { leader: visible(nameOf(leader)), former: former(leader) ? 'yes' : 'no' })}</p>
            : entry.text && <p dir="auto" className="m-0 whitespace-pre-wrap text-muted"><TaskRefText text={entry.text} project={projectId} /></p>}
        </li>;
      })}
    </ol>}
  </section>;
}

type ReadState = { detail: Detail } | { error: BoardProblem };
type Confirmation = { kind: 'archive' } | { kind: 'take-back'; revision: ClaimRevision; todo?: boolean }
  // ADR-0163 Amendment A: the claim revision read (0 for a task no agent held) and the status it was read in.
  | { kind: 'finish'; target: FinishTarget; revision: ClaimRevision; status: BoardTaskModel['status'] };

/** What the details open at: `take-back` asks the take-back question as soon as the claim's revision is read (the card's "Move to ›
 *  Backlog", t-3918). Asked once; Cancel, an error or a re-read never ask it again. */
/** ADR-0163: a card dropped from Doing on To do is taken back (asked here), then put in To do. */
/** ADR-0163 Amendment A: a card dropped on Done or Review (or moved there) asks Mark done or Send to review here. */
export type TaskIntent = 'take-back' | 'take-back-todo' | 'mark-done' | 'send-to-review';

/** t-10932: a task this one waits for, by title and number: a chip that opens its details where the board shows it, else a plain tag. */
function Dependency({ id, task, onOpen }: { id: string; task?: BoardTaskModel; onOpen?: (id: string) => void }) {
  const number = taskNumberOf(id);
  const title = task ? visibleText(task.title).trim() || t('board-task-untitled') : undefined;
  // ADR-0195: where it stands when that matters for this task: in Review (this one can start, not be accepted) or Done.
  const stands = task?.status === 'review' || task?.status === 'done' ? task.status : undefined;
  const words = <>
    {title && <bdi className="min-w-0 wrap-anywhere">{title}</bdi>}
    {number && <span dir="ltr" className="shrink-0 font-mono text-caption text-muted tabular-nums">{visible(number)}</span>}
    {stands && <span className="shrink-0 text-caption text-muted" data-dependency-column={stands}>{t(`board-col-${stands}`)}</span>}
  </>;
  if (!task || !onOpen || !title) return <Tag mono={!title}>{title ? words : <bdi>{visible(id)}</bdi>}</Tag>;
  const label = t('palette-open-task', { id: visible(number ?? id), title });
  return <button type="button" data-task-dependency={id} aria-label={label} title={label} onClick={() => onOpen(task.id)}
    className="ide-chip max-w-full cursor-pointer text-start text-ink hover:border-accent hover:text-strong">{words}</button>;
}

function TakeBackQuestion({ task, board, todo }: { task: BoardTaskModel; board: BoardModel; todo?: boolean }) {
  const { flows, flow } = useProjectFlow(flowKey(board));
  const run = task.flowRun;
  const active = run && flowOfRun(flows, flow, run);
  if (run && run.state !== 'ended' && active?.state === 'enabled' && active.flow) {
    const route = takeBackRoute(active.flow, run.stepId);
    if (route) {
      const { edge, index, keepsCard } = route;
      const next = stepSentence(active.flow, edge.to, active.bindings);
      const action = [next.text, next.code].filter(Boolean).join(' ');
      const then = t('board-task-return-step', { step: action, n: edge.to + 1 });
      const loop = loopPhrase(active.flow, index, edge);
      const question = keepsCard ? t('board-task-take-back-flow', { then })
        : t('board-task-take-back-then', { then, column: t(todo ? 'board-col-todo' : 'board-col-backlog') });
      return <>{question}{loop && <> {loop}</>}</>;
    }
  }
  return <>{t(todo ? 'board-task-take-back-confirm-todo' : 'board-task-take-back-confirm')}</>;
}

function TaskDetails({ api, board, listed, task, close, intent, onOpened, onOpenTask, onGiveBack, gone }: {
  onGiveBack?: () => Promise<void>;
  api: BoardEditApi;
  /** F518994: the task was deleted while this was open: kept to show what was typed, nothing can be done with it. */
  gone?: boolean;
  board: BoardModel;
  listed: boolean;
  task: BoardTaskModel & { taskId: string };
  close: () => void;
  intent?: TaskIntent;
  onOpened: () => void;
  /** t-10932: opens another task's details in place of these (a dependency's chip). */
  onOpenTask?: (id: string) => void;
}) {
  const give = useContext(GiveContext);
  // ADR-0156 slice 2 (t-2155): where the task could go, when the hub answers it (the project shares plan limits).
  const quotaView = useQuotaViewAccess();
  const [state, setState] = useState<ReadState>();
  const [retry, setRetry] = useState(0);
  const [editing, setEditing] = useState<{ task: BoardTaskModel; detail: Detail }>();
  const [confirm, setConfirm] = useState<Confirmation>();
  const [pending, setPending] = useState(false);
  const [problem, setProblem] = useState<BoardProblem>('');
  const [reason, setReason] = useState('');
  const [noteRestored, setNoteRestored] = useState(false);
  const busy = useRef(false);
  const note = useRef<NoteDraft | undefined>(undefined);
  const forgetNote = () => { note.current = undefined; setNoteRestored(false); };
  useLeavingDraft(confirm?.kind === 'finish' ? note.current?.key : undefined, (leaving) => {
    const n = note.current;
    if (!n?.text) return;
    return !busy.current ? n : leaving ? { ...n, uncertain: true } : draftBusy;
  });
  useWindowDraft(JSON.stringify([boardKey(board), task.taskId]), () => {
    const n = note.current;
    note.current = undefined;
    if (n?.text && !busy.current) return { key: n.key, value: n };
  });
  const genRef = useRef(0);
  const intentLeft = useRef(intent);
  const read = api.read;
  const { projectId } = board;
  const { taskId } = task;
  useEffect(() => {
    genRef.current++;
    busy.current = false;
    intentLeft.current = intent;
    setEditing(undefined);
    setConfirm(undefined);
    setPending(false);
    setProblem('');
    setReason('');
    return () => { genRef.current++; busy.current = false; };
  }, [projectId, taskId]); // eslint-disable-line react-hooks/exhaustive-deps
  // F518995: a task that leaves Open while it is being edited (taken, finished or sent to review elsewhere) no longer drops the editor and
  // its words: the edit is paused for good, and only Cancel ends it, so nothing is saved over what changed.
  const [left, setLeft] = useState<BoardTaskModel['status']>();
  useEffect(() => { if (task.status !== 'open' && editing) setLeft(task.status); }, [task.status]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => { if (!editing) setLeft(undefined); }, [editing]);
  useEffect(() => {
    if (!read) return;
    let live = true;
    setState(undefined);
    void read(projectId, taskId).then(detail => { if (live) setState({ detail }); },
      error => { if (live) setState({ error: error?.code === 'rate.limited' ? 'board-task-read-rate' : boardEditError(error) }); });
    return () => { live = false; };
  }, [read, projectId, taskId, task.historyPos, task.status, task.ownerId, retry]);

  // `keep`: a failure leaves the question open (a finish's reason stays typed, its error shown in it).
  const run = async (action: () => Promise<void>, dismiss = false, keep = false) => {
    if (busy.current) return;
    busy.current = true;
    const gen = genRef.current;
    setPending(true);
    setProblem('');
    try {
      await action();
      if (genRef.current !== gen) return;
      forgetNote();
      setConfirm(undefined);
      if (dismiss) close();
      else setRetry(value => value + 1);
    } catch (error) {
      if (genRef.current !== gen) return;
      setProblem(boardProblem(error));
      if (keep && note.current) note.current.uncertain ||= uncertainSave(error);
      if (!keep) setConfirm(undefined);
      setRetry(value => value + 1);
    } finally {
      if (genRef.current === gen) {
        busy.current = false;
        setPending(false);
      }
    }
  };

  const detail = state && 'detail' in state ? state.detail : undefined;
  const edit = api.edit;
  const takeBack = api.takeBack;
  const canEdit = edit && (board.shared || detail) && task.status === 'open';
  const canArchive = edit && (board.shared || detail) && (task.status === 'open' || task.status === 'done');
  const revision = detail?.claimRevision;
  // A claimed task's claim as read: what Take back and a person's finish name.
  const held = task.status === 'claimed' && revision != null && revision.toString() !== '0';
  const canTakeBack = !!takeBack && held;
  // t-16645: the project is on one machine and its agents' board is that machine's alone: the hub lists the card without its words, so
  // asking again cannot help (ADR-0206).
  const keptOnMachine = listed && !board.shared && !board.writer && !!state && 'error' in state && state.error === 'refusal-task-gone';
  const ownerId = task.ownerId;
  // ADR-0163 Amendment A: an open task needs no claim; a claimed one is moved at the claim read, which ends it as Take back does.
  // t-6432: the claim read is enough, so a machine's own board, which has no Take back from the window, finishes a claimed task too.
  const finish = api.finish;
  const canFinish = !!finish && (task.status === 'open' || held);
  useEffect(() => {
    const wanted = intentLeft.current;
    if (!wanted || !state) return;
    intentLeft.current = undefined;
    if ((wanted === 'take-back' || wanted === 'take-back-todo') && canTakeBack && revision != null) {
      setConfirm({ kind: 'take-back', revision, todo: wanted === 'take-back-todo' && !!edit && !!api.stage });
    }
    if ((wanted === 'mark-done' || wanted === 'send-to-review') && canFinish) {
      const target = wanted === 'mark-done' ? 'done' : 'review';
      const claim = task.status === 'claimed' && revision != null ? revision : 0;
      const key = JSON.stringify(['task-note', boardKey(board), taskId, target, String(claim)]);
      const left = takeKeptDraft(key) as NoteDraft | undefined;
      const saved = typeof left?.text === 'string' ? { key, text: left.text, uncertain: !!left.uncertain } : undefined;
      note.current = saved ?? { key, text: '', uncertain: false };
      setReason(note.current.text);
      setNoteRestored(!!saved);
      setConfirm({ kind: 'finish', target, revision: claim, status: task.status });
    }
  }, [state, canTakeBack, canFinish, revision, edit, api.stage, task.status]);
  const canReassign = canTakeBack && give && ownerId &&
    giveCandidates(give.agents, projectId, give.online).some(({ agent }) => canReplaceOn(give, agent, ownerId));
  const queue = canEdit ? backlog(board.tasks) : [];
  const at = queue.findIndex(item => item.id === task.id);
  const move = (offset: -1 | 1) => {
    if (!canEdit || !edit || at < 0 || !queue[at + offset]) return;
    const beforeTaskId = queue[at + (offset < 0 ? -1 : 2)]?.taskId ?? '';
    void run(() => edit(projectId, { place: { taskId, beforeTaskId } }));
  };

  // F518994: while the link is away, or the task is gone, the editor keeps what was typed with Save off and says why.
  const paused = gone ? 'board-task-gone-meanwhile' : api.away ? 'link-offline' : undefined;
  // F518995: taken while it was being edited (no longer open): the editor alone stays with what was typed, Save off; nothing is saved over
  // the claim. Cancel goes back to the task as it is now.
  // In the same render as the change, before the latch's effect: the editor must not unmount for one render (it would lose its words).
  const leftAs = left ?? (editing && task.status !== 'open' ? task.status : undefined);
  const taken = !paused && !!editing && !!leftAs;
  const byWhom = leftAs === 'claimed' && !!task.owner;
  const editorPaused = paused ?? (taken ? (leftAs === 'claimed' ? (byWhom ? 'board-task-taken-meanwhile-by' : 'board-task-taken-meanwhile') : 'board-task-closed-meanwhile') : undefined);
  if (editing && (canEdit || editorPaused) && edit) return <TaskEditor key={taskDraftKey(board, editing.task)} board={board} task={editing.task} detail={editing.detail} edit={edit} paused={editorPaused}
    {...(taken && byWhom ? { pausedArgs: { who: visible(task.owner) } } : {})}
    onDone={() => { setEditing(undefined); setRetry(value => value + 1); }} onCancel={() => setEditing(undefined)} />;
  const claimChanged = (confirm?.kind === 'take-back' && !!state && revision?.toString() !== confirm.revision.toString())
    || (confirm?.kind === 'finish' && !!state && (task.status !== confirm.status
      || (confirm.status === 'claimed' && revision?.toString() !== confirm.revision.toString())));
  const holder = task.owner || ownerId || '';
  const column = listed ? columnOf(task, !!(board.shared || board.writer) && !!api.stage) : undefined;
  const reasonTooLong = byteLength(reason) > 512;
  const confirmLine = (c: Confirmation) => {
    if (c.kind === 'archive') return t('board-task-archive-confirm');
    if (c.kind === 'take-back') return <TakeBackQuestion task={task} board={board} todo={c.todo} />;
    const held = c.status === 'claimed';
    if (c.target === 'done') return held ? t('board-task-mark-done-confirm-held', { agent: visible(holder) }) : t('board-task-mark-done-confirm');
    return held ? t('board-task-send-to-review-confirm-held', { agent: visible(holder) }) : t('board-task-send-to-review-confirm');
  };

  const nameOf = (id: string) => give?.agents.find(agent => agent.id === id)?.name ?? id;
  const former = useFormerLeader(board);
  return <fieldset disabled={!!paused} className="m-0 grid min-w-0 gap-4 border-0 p-0" data-board-details-paused={paused}>
    {paused && <p className="m-0 text-sm text-muted" role="status">{t(paused)}</p>}
    {canEdit && detail && !!leftDraft(taskDraftKey(board, task), fieldsOf(task, detail)) &&
      <p role="status" className="m-0 text-sm text-muted">{t('board-draft-edit')}</p>}
    <Holder task={task} onOpened={onOpened} />
    <TaskFlowSection flowKey={flowKey(board)} task={task} pending={pending}
      column={column && t(`board-col-${column}`)}
      todoLabels={listed && !task.fields?.archived && !task.fields?.releaseReason &&
        column === 'todo' ? task.fields?.labels ?? [] : undefined}
      onGiveBack={onGiveBack && !confirm ? () => void run(onGiveBack) : undefined} />
    {!state && read && <p role="status" className="m-0 text-sm text-muted">{t('board-task-loading')}</p>}
    {state && 'error' in state && <div className="flex flex-wrap items-center gap-2">
      {column && <Tag>{t(`board-col-${column}`)}</Tag>}
      {listed && task.status === 'done' && (task.owner || task.ownerHidden) &&
        <bdi className="text-sm wrap-anywhere">{task.owner ? visible(task.owner) : t('board-owner-elsewhere')}</bdi>}
      {keptOnMachine ? <p role="status" className="m-0 text-sm text-muted" data-task-kept="">{t('board-task-kept-on-machine')}</p> : <>
        <p role="alert" className="m-0 text-sm text-danger">{listed && state.error === 'refusal-task-gone' ? t('board-task-read-failed') : boardText(state.error)}</p>
        <Button size="sm" onClick={() => setRetry(value => value + 1)}>{t('board-task-retry')}</Button>
      </>}
    </div>}
    {detail && <>
      {detail.detail && <p dir="auto" className="m-0 whitespace-pre-wrap text-body wrap-anywhere"><TaskRefText text={detail.detail} shown={visibleText} project={board.projectId} /></p>}
      {!!detail.dependsOn?.length && <section className="grid gap-1">
        <h3 className="m-0 text-sm font-semibold normal-case tracking-normal">{t('board-task-field-dependencies')}</h3>
        <ul className="m-0 flex list-none flex-wrap gap-1 p-0">
          {detail.dependsOn.map(id => <li key={id} className="max-w-full"><Dependency id={id} task={board.tasks.find(item => item.taskId === id)} onOpen={onOpenTask} /></li>)}
        </ul>
      </section>}
    </>}
    {problem && confirm?.kind !== 'finish' && <p role="alert" className="m-0 text-sm text-danger">{boardText(problem)}</p>}
    {confirm ? <div className="grid gap-2 rounded-m border border-edge bg-surface-1 p-3">
      <p className="m-0 text-sm">{claimChanged ? t('board-task-claim-changed') : confirmLine(confirm)}</p>
      {confirm.kind === 'finish' && noteRestored && <div data-task-draft="" className="flex flex-wrap items-center gap-2 text-sm text-muted">
        <span role="status">{t(note.current?.uncertain ? 'board-draft-uncertain' : 'board-draft-unsaved')}</span>
        <Button size="sm" disabled={pending} onClick={() => {
          if (note.current) { note.current.text = ''; note.current.uncertain = false; }
          setReason(''); setNoteRestored(false);
        }}>{t('board-draft-undo')}</Button>
      </div>}
      {confirm.kind === 'finish' && !claimChanged && <label className="grid min-w-0 gap-1 text-sm font-medium">
        {t(confirm.target === 'done' ? 'board-task-finish-reason' : 'board-task-review-note')}
        <textarea rows={2} dir="auto" maxLength={512} value={reason} disabled={pending} aria-invalid={reasonTooLong}
          className="min-h-11 w-full rounded-s border border-input-line bg-input px-2 py-1 text-body"
          onChange={event => {
            if (note.current) note.current.text = event.target.value;
            setReason(event.target.value);
          }} />
        {reasonTooLong && <span role="alert" className="text-caption text-danger">{t('board-task-finish-reason-limit')}</span>}
      </label>}
      {/* F518904: a finish that failed keeps its question open with the reason as typed; why it failed is said in it. */}
      {problem && confirm.kind === 'finish' && <p role="alert" className="m-0 text-sm text-danger">{boardText(problem)}</p>}
      <div className="flex flex-wrap gap-2">
        <Button size="sm" disabled={pending} onClick={() => { forgetNote(); setConfirm(undefined); }}>{t('give-cancel')}</Button>
        {confirm.kind === 'archive' && canArchive && edit && <Button size="sm" variant="danger" disabled={pending}
          onClick={() => void run(() => edit(projectId, { archive: { taskId, archived: true } }), true)}>{t('board-task-archive')}</Button>}
        {confirm.kind === 'take-back' && canTakeBack && takeBack && !claimChanged && <Button size="sm" variant="danger" disabled={pending}
          onClick={() => void run(async () => {
            await takeBack(projectId, taskId, confirm.revision);
            // The take-back left it open in the Backlog; the drop asked for To do.
            if (confirm.todo && edit) await edit(projectId, { change: { taskId, stage: STAGE_TODO } });
          })}>{t('board-task-take-back')}</Button>}
        {/* ADR-0163 Amendment A: the person presses it; a held Enter never decides (t-3918). */}
        {confirm.kind === 'finish' && canFinish && finish && !claimChanged && <Button size="sm" variant="primary" disabled={pending || reasonTooLong}
          onClick={() => void run(() => finish(projectId, taskId, confirm.target, confirm.revision, reason.trim()), true, true)}>
          {t(confirm.target === 'done' ? 'board-task-mark-done' : 'board-task-send-to-review')}</Button>}
      </div>
    </div> : <div className="flex flex-wrap gap-2 empty:hidden">
      {canEdit && detail && <Button size="sm" disabled={pending} onClick={() => { setProblem(''); setEditing({ task, detail }); }}>{t('board-task-edit')}</Button>}
      {canEdit && at >= 0 && <>
        <Button size="sm" disabled={pending || at === 0} onClick={() => move(-1)}>{t('board-task-move-up')}</Button>
        <Button size="sm" disabled={pending || at >= queue.length - 1} onClick={() => move(1)}>{t('board-task-move-down')}</Button>
      </>}
      {canArchive && <Button size="sm" variant="danger-ghost" disabled={pending} onClick={() => setConfirm({ kind: 'archive' })}>{t('board-task-archive')}</Button>}
      {canTakeBack && revision != null && <Button size="sm" disabled={pending} onClick={() => setConfirm({ kind: 'take-back', revision })}>{t('board-task-take-back')}</Button>}
      {canReassign && ownerId && revision != null && <Button size="sm" disabled={pending} onClick={() =>
        giveAsk.ask({ ...giveTaskOf(board, task), replacement: { ownerId, revision } })}>{t('board-task-reassign')}</Button>}
    </div>}
    <CheckpointSection board={board} task={task} transfer={api.transfer} transferShared={api.transferShared} onMoved={() => setRetry(value => value + 1)} />
    {quotaView?.advice && task.status !== 'done' && <RouteAdviceSection access={quotaView} projectId={projectId}
      boardNode={board.writer?.id ?? ''} taskId={taskId} />}
    {detail && <History entries={detail.history ?? []} nameOf={nameOf} former={former} projectId={board.projectId} />}
  </fieldset>;
}

function TaskLookup({ onPick }: { onPick: (id: string) => void }) {
  const [id, setId] = useState('');
  const [invalid, setInvalid] = useState(false);
  return <form className="grid gap-3" onSubmit={event => {
    event.preventDefault();
    const taskId = id.trim();
    if (!taskId || taskId.length > 128 || /[/\s\p{Cc}]/u.test(taskId) || hasHidden(taskId)) {
      setInvalid(true);
      return;
    }
    onPick(taskId);
  }}>
    <label className="grid gap-1 text-sm font-medium">{t('board-task-id')}
      <input className="min-h-11 rounded-s border border-input-line bg-input px-2 font-mono" dir="ltr"
        required maxLength={128} value={id} aria-invalid={invalid} onChange={event => { setId(event.target.value); setInvalid(false); }} />
    </label>
    {invalid && <p className="m-0 text-sm text-danger" role="alert">{t('board-task-id-invalid')}</p>}
    <Button className="justify-self-end" type="submit" variant="primary">{t('board-task-find')}</Button>
  </form>;
}

export function BoardTaskDialog({ board, task, api, lookup, intent, todo, onClose, onNavigate, onOpenTask, returnFocus, fallbackFocus, onGiveBack, gone }: {
  onGiveBack?: () => Promise<void>;
  board: BoardModel;
  task?: BoardTaskModel;
  /** F518994: `task` is the last the dialog showed; the board no longer has it. */
  gone?: boolean;
  api: BoardEditApi;
  lookup?: boolean;
  intent?: TaskIntent;
  /** ADR-0163: the new task is added in To do (its column's add), not the Backlog. */
  todo?: boolean;
  onClose: () => void;
  /** Called after the details opened something elsewhere (the holder): the place the board sits in makes way for it. */
  onNavigate?: () => void;
  /** t-10932: shows another task of the board in place of this one (a dependency's chip); its Close goes back where this one would. */
  onOpenTask?: (id: string) => void;
  returnFocus?: HTMLElement;
  fallbackFocus?: () => HTMLElement | null;
}) {
  const content = useRef<HTMLDivElement>(null);
  const room = useKeyboardRoom();
  useLayoutEffect(() => {
    // When the keyboard shortens the dialog, keep the current field in its scrollable part.
    const field = document.activeElement;
    if (room && field instanceof HTMLElement && content.current?.contains(field)) {
      field.scrollIntoView?.({ block: 'nearest', inline: 'nearest' });
    }
  }, [room]);
  const close = useRef<HTMLButtonElement>(null);
  // An opened agent keeps the focus it took: the details do not hand it back to the card.
  const navigated = useRef(false);
  const opened = () => { navigated.current = true; onClose(); onNavigate?.(); };
  const [found, setFound] = useState<string>();
  const picked = task ?? (found ? { id: found, taskId: found, title: t('board-task-by-id', { id: found }), status: 'open' as const, owner: '' } : undefined);
  const title = picked ? visibleText(picked.title).trim() || t('board-task-untitled') : (lookup ? t('board-task-find') : todo ? t('board-task-add-to', { column: t('board-col-todo') }) : t('board-task-add'));
  const [saving, setSaving] = useState(false);
  useEscapeFromFirstPaint(() => { if (!saving) onClose(); });
  let body: ReactNode;
  if (picked?.taskId) body = <TaskDetails onGiveBack={onGiveBack} listed={!!task && !gone} api={api} board={board} task={{ ...picked, taskId: picked.taskId }} close={onClose} intent={task ? intent : undefined} onOpened={opened} {...(task && onOpenTask ? { onOpenTask } : {})} {...(gone ? { gone } : {})} />;
  else if (lookup) body = <TaskLookup onPick={setFound} />;
  else if (!task && api.edit) body = <TaskEditor key={taskDraftKey(board, undefined, todo ? STAGE_TODO : undefined)} board={board} edit={api.edit} {...(todo ? { stage: STAGE_TODO } : {})} {...(api.away ? { paused: 'link-offline' } : {})} onDone={onClose} onCancel={onClose} />;
  return <Dialog.Root open onOpenChange={open => { if (!open) onClose(); }}>
    <Dialog.Portal>
      <Dialog.Overlay className="fixed inset-0 z-40 bg-surface-0/70 backdrop-blur-sm" />
      <Dialog.Content data-board-task-dialog="" aria-describedby={undefined} ref={content}
        style={room && {
          top: `calc(${room.top + room.height / 2}px + env(safe-area-inset-top, 0px) / 2)`,
          maxHeight: `calc(${room.height}px - env(safe-area-inset-top, 0px) - 1rem)`,
          maxWidth: 'calc(100vw - 2rem - env(safe-area-inset-left, 0px) - env(safe-area-inset-right, 0px))',
        }}
        // t-10886: the keyboard starts on Close, as it did before the task's number (a button, to copy it) came first in the header.
        onOpenAutoFocus={event => { if (close.current) { event.preventDefault(); close.current.focus(); } }}
        onEscapeKeyDown={event => { if (saving || belowAnotherDialog(content.current)) event.preventDefault(); }}
        // F518905: a save on its way is not left by a click outside either; Cancel and Close still leave it.
        onInteractOutside={event => { if (saving) event.preventDefault(); }}
        onKeyDown={event => { if (!event.ctrlKey && !event.metaKey && !event.altKey && event.key.length === 1) event.stopPropagation(); }}
        onCloseAutoFocus={event => {
          if (navigated.current) { event.preventDefault(); return; }
          restoreDialogFocus(event, () => returnFocus ?? null, fallbackFocus);
        }}
        className="fixed left-1/2 top-1/2 z-50 grid max-h-[calc(100dvh-2rem)] w-[min(42rem,calc(100vw-2rem))] -translate-x-1/2 -translate-y-1/2 gap-4 overflow-auto rounded-l border border-line bg-surface-raised p-4 shadow-pop sm:p-5">
        <header className="flex items-start gap-3">
          <span aria-hidden className="kit-chip kit-tone-accent"><Icon name="board" className="size-4" /></span>
          <div className="grid min-w-0 flex-1 gap-0.5">
            <Dialog.Title dir="auto" className="m-0 text-base font-semibold normal-case tracking-normal wrap-anywhere">{title}</Dialog.Title>
            {taskNumberOf(task?.taskId) && <TaskNumber id={task?.taskId as string} className="w-fit" />}
          </div>
          <Dialog.Close ref={close} className="ide-iconbtn" aria-label={t('diff-close')}><Icon name="close" /></Dialog.Close>
        </header>
        <EditorSaving.Provider value={setSaving}>{body}</EditorSaving.Provider>
      </Dialog.Content>
    </Dialog.Portal>
  </Dialog.Root>;
}
