// What a row of the Agents list draws of its agent, one face per view (net/listView.ts, docs/ux/agent-cards.md section 8). The row itself, its
// menu, its tools and its back are Explorer's: a face is words and marks only.
import { memo } from 'react';
import { t } from '../i18n';
import { agentKind, type AgentTileModel } from '../model';
import type { Facts } from './CardFace';
import type { AgentNumberLabel } from '../net/agentNumber';
import { cpuWords } from '../net/agentResources';
import type { Column, ListView } from '../net/listView';
import type { AgentRoleV } from '../net/team';
import { kindWords, visible } from '../net/view';
import { AgentNumber } from './AgentNumber';
import { plain } from './boardColumns';
import { CardNoAsk } from './CardFace';
import { FinishedMark } from './FinishedMark';
import { CpuStrip } from './CpuStrip';
import { Icon, type IconName } from './Icon';
import { RoleBadge } from './kit';
import { LimitChip } from './Quota';
import { ContextBar, hasContextBar } from './SessionBar';
import { CONTEXT_WARN_PERCENT, contextLabel, contextPercent } from './sessionChoice';
import { QuietNote, StateAvatar } from './StateAvatar';
import { shownState } from './StateBadge';
import './agentViews.css';

// Keep actions, custom layouts and the card back outside this boundary.
// A face reads only these fields of a freshly built agent model.
// Compare time by the displayed words, so a clock tick still updates age and stale figures.
export interface FaceProps {
  agent: AgentTileModel;
  number?: AgentNumberLabel;
  role?: AgentRoleV;
  doing?: string;
  age?: string;
  figure?: string;
  title?: string;
  old?: boolean;
  /** "3 unread", on the phone's list only: a wide window has the chip on the agent's tile and pane. */
  mail?: string;
  /** Unread messages, drawn as a figure in the views of a wide window. */
  unread?: number;
  /** Detailed only: the board task in hand, and its machine where the list does not already name it. */
  task?: Facts['work'];
  machine?: string;
  language: string;
}

const stateWords = (a: AgentTileModel) => shownState(a).word ?? t(`state-${a.state}`);

function NameCell({ agent: a, number, role }: Pick<FaceProps, 'agent' | 'number' | 'role'>) {
  return <span className="flex min-w-0 items-baseline overflow-hidden" data-agent-name-cell>
    {/* The name gives way before its number does (t-2346), but a machine before "#N" gives way before the name (t-15613): it shrinks
        first, down to " #N", and is whole in the tooltip. */}
    <span className="min-w-0 shrink truncate" data-agent-name>{visible(a.name)}</span>
    <AgentNumber label={number} fit className="ms-1.5 shrink-[999]" />
    {/* t-5806: its team role in a word, one letter where the row is narrow (the word stays its accessible name and tooltip). */}
    <RoleBadge {...role} fit="row" className="ms-1.5 self-center" />
    {a.parentName && <span data-agent-parent className="@container flex min-w-0 flex-1 items-baseline overflow-hidden">
      {/* Use the space after the name. If the note cannot keep 3rem plus its leading gap, the tooltip still names the parent. */}
      <span className="ms-1.5 hidden min-w-12 truncate text-xs font-normal text-muted @min-[3.375rem]:block"><Icon name="helper" className="me-0.5 inline size-3 align-[-0.125em] rtl:-scale-x-100" />{t('helper-started-by', { name: visible(a.parentName) })}</span>
    </span>}
  </span>;
}

function ModelFacts({ agent: a, figure, title, old }: Pick<FaceProps, 'agent' | 'figure' | 'title' | 'old'>) {
  return <>
    <span className="@container flex min-w-0 flex-1 items-center gap-1 overflow-hidden" data-agent-model-line>
      <span className="min-w-0 truncate">{visible(plain(a.model ?? '', 48)) || kindWords(agentKind(a))}</span>
      {visible(plain(a.model ?? '', 48)) && visible(plain(a.effort ?? '', 24)) && (
        <span className="hidden flex-none whitespace-nowrap text-muted @[7.5rem]:inline" data-agent-effort>· {visible(plain(a.effort ?? '', 24))}</span>
      )}
    </span>
    {/* t-6626: only with a context to show; an empty box would still be a second item on the line. */}
    {hasContextBar(a.session) && <span className="hidden flex-none items-center @[12rem]:inline-flex" data-agent-context>
      <ContextBar session={a.session} compact />
    </span>}
    {/* t-11669 step 4 (the maintainer asked to see it): what the agent uses, "12% · 1.2 GB", while its machine reads it; it gives way
        first where the line is narrow (the pane head and the machine's table still say it). Absent is absent. */}
    {figure && <span className={`hidden flex-none tabular-nums @[14rem]:inline ${old ? 'italic' : ''}`} data-agent-use-line=""
      title={title}>{figure}</span>}
  </>;
}

function Unread({ count }: { count?: number }) {
  if (!count) return null;
  const words = t('agent-unread', { count });
  return <span className="agent-unread" role="img" aria-label={words} title={words} data-agent-mail><Icon name="chat" className="size-3" /><span aria-hidden>{count}</span></span>;
}

const EndMarks = ({ agent: a }: { agent: AgentTileModel }) => <>
  <CardNoAsk agent={a} />
  <FinishedMark agentId={a.id} compact />
  <QuietNote agent={a} className="flex-none text-xs font-normal text-muted" />
</>;

/** Today's row until 0.3.107, kept as the design "Classic". */
function ClassicFace({ agent: a, number, role, doing, age, figure, title, old, mail }: FaceProps) {
  return <>
    <StateAvatar agent={a} needsYou={a.state === 'needs-you'} />
    <span className="flex min-w-0 flex-1 flex-col gap-0.5" data-agent-lines>
      <NameCell agent={a} number={number} role={role} />
      {/* Line two (t-5849): model · effort (or kind when unknown) and compact context bar; Needs-you keeps its request words so it is never hidden. */}
      <span className="flex h-4 min-w-0 items-center gap-2 overflow-hidden text-xs leading-4 font-normal text-muted" data-agent-facts>
        <span className="sr-only" data-agent-state-words>{stateWords(a)}{age ? ` · ${age}` : ''}</span>
        {mail && <span className="flex-none text-ink" data-agent-mail>{mail}</span>}
        {doing && a.state === 'needs-you' ? (
          <span className="min-w-0 shrink truncate text-ink" dir="auto" data-agent-doing>{visible(doing)}</span>
        ) : (
          <ModelFacts agent={a} figure={figure} title={title} old={old} />
        )}
      </span>
      <LimitChip agent={a} compact fit />
    </span>
    <EndMarks agent={a} />
  </>;
}

/** Line: the most agents on one screen. What the line leaves out is in the row's tooltip and its back. */
function LineFace({ agent: a, number, role, age, unread, mail }: FaceProps) {
  return <>
    <StateAvatar agent={a} needsYou={a.state === 'needs-you'} />
    <span className="flex min-w-0 flex-1 items-center gap-1.5" data-agent-lines>
      <span className="grid min-w-0 flex-1"><NameCell agent={a} number={number} role={role} /></span>
      <span className="sr-only" data-agent-state-words>{stateWords(a)}{age ? ` · ${age}` : ''}</span>
      <LimitChip agent={a} compact fit />
      {mail ? <span className="flex-none text-xs font-normal text-ink" data-agent-mail>{mail}</span> : <Unread count={unread} />}
      {a.state === 'needs-you' ? <span aria-hidden className="agent-state-word" data-shown={shownState(a).state}>{stateWords(a)}</span>
        : a.background ? <span aria-hidden className="agent-state-word" data-shown="idle" title={stateWords(a)}>{t('state-idle-background-tight')}</span>
        : age && <span aria-hidden className="flex-none text-xs font-normal text-muted" data-agent-age>{age}</span>}
    </span>
    <EndMarks agent={a} />
  </>;
}

const StateLine = ({ agent: a, age }: Pick<FaceProps, 'agent' | 'age'>) =>
  <span className={`flex min-w-0 items-baseline gap-1.5 text-xs leading-4 font-normal ${a.background ? 'flex-wrap whitespace-normal' : 'h-4'} @max-[10rem]:h-auto @max-[10rem]:flex-wrap @max-[10rem]:whitespace-normal`} data-agent-state-words>
    <span className="agent-state-word" data-shown={shownState(a).state}>{stateWords(a)}</span>
    {age && <span className="flex-none text-muted">{age}</span>}
  </span>;

/** What the agent does, on one line; what it asks the person for is read whole and takes the lines it needs (t-15741). */
const DoingLine = ({ agent: a, doing }: { agent: AgentTileModel; doing: string }) =>
  <span className={`min-w-0 text-xs leading-4 font-normal text-ink ${a.state === 'needs-you' ? 'line-clamp-3 whitespace-normal' : 'truncate'}`} dir="auto" data-agent-doing>{visible(doing)}</span>;

/** Card: everything Classic says, and in words the state, since when, and what the agent does or asks. An idle agent keeps two lines. */
function CardFace({ agent: a, number, role, doing, age, figure, title, old, unread, mail }: FaceProps) {
  const idle = a.state === 'idle' && !a.background;
  return <>
    <StateAvatar agent={a} needsYou={a.state === 'needs-you'} />
    <span className="flex min-w-0 flex-1 flex-col gap-0.5" data-agent-lines>
      <span className="flex min-w-0 items-center gap-1.5">
        <span className="grid min-w-0 flex-1"><NameCell agent={a} number={number} role={role} /></span>
        {!mail && <Unread count={unread} />}
        {/* The note on who started it keeps the room it had: the time is in the tooltip then. */}
        {idle && age && !a.parentName && <span aria-hidden className="flex-none text-xs font-normal text-muted" data-agent-age>{age}</span>}
      </span>
      {idle ? <span className="sr-only" data-agent-state-words>{stateWords(a)}{age ? ` · ${age}` : ''}</span>
        : <StateLine agent={a} age={age} />}
      {doing && !idle && <DoingLine agent={a} doing={doing} />}
      <span className="flex h-4 min-w-0 items-center gap-2 overflow-hidden text-xs leading-4 font-normal text-muted" data-agent-facts>
        {mail && <span className="flex-none text-ink" data-agent-mail>{mail}</span>}
        <ModelFacts agent={a} figure={figure} title={title} old={old} />
      </span>
      <LimitChip agent={a} compact fit />
    </span>
    <EndMarks agent={a} />
  </>;
}

const Meter = ({ label, percent, warn, said, title }: { label: string; percent: number; warn?: boolean; said: string; title?: string }) =>
  <span className="agent-meter" title={title}>
    <span className="text-muted">{label}</span>
    {/* The figure beside it says it: the bar is a picture of that. */}
    <span className="agent-meter__track" aria-hidden><span style={{ inlineSize: `${percent > 0 ? Math.max(percent, 2) : 0}%` }} /></span>
    <span className="tabular-nums" data-warn={warn || undefined}>{said}</span>
  </span>;
const Fact = ({ icon, words, what }: { icon: IconName; words: string; what: string }) =>
  <span className="agent-fact" data-agent-fact={what}><Icon name={icon} className="size-3" /><bdi className="truncate">{words}</bdi></span>;

/** Detailed: Card, and the task in hand, the plan's steps, the last processor readings, context and use as meters, machine, branch and changed
 *  files. An idle agent is as in Card. What an agent does not say has no line. */
function DetailFace(face: FaceProps) {
  const { agent: a, number, role, doing, age, figure, title, old, unread, mail, task, machine } = face;
  if (a.state === 'idle') return <CardFace {...face} />;
  const context = contextPercent(a.session);
  const word = contextLabel(a.session);
  const model = visible(plain(a.model ?? '', 48));
  const effort = visible(plain(a.effort ?? '', 24));
  return <>
    <StateAvatar agent={a} needsYou={a.state === 'needs-you'} />
    <span className="flex min-w-0 flex-1 flex-col gap-1" data-agent-lines>
      <span className="flex min-w-0 items-center gap-1.5">
        <span className="grid min-w-0 flex-1"><NameCell agent={a} number={number} role={role} /></span>
        {!mail && <Unread count={unread} />}
      </span>
      <StateLine agent={a} age={age} />
      {doing && <DoingLine agent={a} doing={doing} />}
      {mail && <span className="text-xs font-normal text-ink" data-agent-mail>{mail}</span>}
      {task?.task && <Fact icon="board" what="task" words={[task.taskId, visible(plain(task.task, 160))].filter(Boolean).join(' ')} />}
      {a.plan && <Fact icon="step" what="plan" words={t('fleet-tile-plan-said', { ...a.plan })} />}
      {a.state === 'working' && !old && figure && <CpuStrip history={a.resources?.history} inline />}
      {context !== undefined && word && <Meter label={t('list-view-context')} percent={context} warn={context >= CONTEXT_WARN_PERCENT} said={t(word.key === 'session-context' ? 'agent-use-cpu-percent' : 'agent-use-cpu-under-one', { percent: word.percent })} title={t(word.key, { percent: word.percent })} />}
      {figure && a.resources && <span className={`grid ${old ? 'italic' : ''}`} data-agent-use-line=""><Meter label={t('agent-use-col-cpu')} percent={a.resources.cpuPermille / 10} said={figure} title={title} /></span>}
      <span className="agent-facts" data-agent-facts>
        <span className="agent-fact" data-agent-model-line><bdi className="truncate">{model ? [model, effort].filter(Boolean).join(' · ') : kindWords(agentKind(a))}</bdi></span>
        {machine && <Fact icon="machine" what="machine" words={visible(machine)} />}
        {a.branch && <Fact icon="branch" what="branch" words={visible(a.branch)} />}
        {(a.filesChanged ?? 0) > 0 && a.git !== false && <Fact icon="files" what="files" words={t('changes-files', { count: a.filesChanged ?? 0 })} />}
      </span>
      <LimitChip agent={a} compact fit />
    </span>
    <EndMarks agent={a} />
  </>;
}

const contextWord = (a: AgentTileModel) => {
  const word = contextLabel(a.session);
  return word && t(word.key === 'session-context' ? 'agent-use-cpu-percent' : 'agent-use-cpu-under-one', { percent: word.percent });
};

/** Tiles: read at a glance. The mark, the time, the name, the state and how full the context is; the rest is in the tooltip and on the back. */
function TileFace({ agent: a, number, role, age, unread, mail }: FaceProps) {
  const context = contextPercent(a.session);
  return <span className="agent-tile" data-agent-lines>
    <span className="flex min-w-0 items-center gap-1.5">
      <StateAvatar agent={a} needsYou={a.state === 'needs-you'} />
      <span className="flex-1" />
      <EndMarks agent={a} />
      <Unread count={unread ?? (mail ? a.unreadMessages : undefined)} />
    </span>
    <span className="grid min-w-0"><NameCell agent={{ ...a, parentName: undefined }} number={number} role={role} /></span>
    <span className={`flex min-w-0 items-baseline gap-1.5 text-xs font-normal ${a.background ? 'flex-wrap whitespace-normal' : ''}`} data-agent-state-words><span className="agent-state-word" data-shown={shownState(a).state}>{stateWords(a)}</span>
      {age && <span className="min-w-0 truncate text-muted" data-agent-age>{age}</span>}
      {a.parentName && <span data-agent-parent className="flex min-w-0 text-muted" title={t('helper-started-by', { name: visible(a.parentName) })}><Icon name="helper" className="size-3 rtl:-scale-x-100" /><span className="sr-only">{t('helper-started-by', { name: visible(a.parentName) })}</span></span>}</span>
    {context !== undefined && <span className="agent-tile__context" title={t('session-context', { percent: context })}>
      <span className="agent-meter__track" aria-hidden><span style={{ inlineSize: `${context > 0 ? Math.max(context, 2) : 0}%` }} /></span>
      <span className="sr-only">{t('list-view-context')}</span><span className="tabular-nums" data-warn={context >= CONTEXT_WARN_PERCENT || undefined}>{contextWord(a)}</span></span>}
    <LimitChip agent={a} compact fit />
  </span>;
}

/** Table: one line, a cell a column (AgentTable.tsx has their heads). A narrow list shows the first columns. */
function TableFace({ agent: a, number, role, age, unread, mail, task, machine }: FaceProps) {
  const cell = (column: Column, words?: string, title?: string) => <span data-cell={column} className="min-w-0 truncate" title={title}>{words ?? ''}</span>;
  const context = contextPercent(a.session);
  const model = visible(plain(a.model ?? '', 48));
  return <>
    <StateAvatar agent={a} needsYou={a.state === 'needs-you'} />
    <span className="agent-table__row" data-agent-lines>
      <span data-cell="agent" className="flex min-w-0 items-center gap-1.5"><span className="grid min-w-0 flex-1"><NameCell agent={{ ...a, parentName: undefined }} number={number} role={role} /></span>
        <LimitChip agent={a} compact figure /><EndMarks agent={a} /><Unread count={unread ?? (mail ? a.unreadMessages : undefined)} /></span>
      <span data-cell="state" className="agent-state-word truncate" data-shown={shownState(a).state} title={stateWords(a)} data-agent-state-words>{a.background && a.state === 'idle' ? t('state-idle-background-tight') : shownState(a).short ?? stateWords(a)}</span>
      {cell('time', age)}
      <span data-cell="context" className="tabular-nums" data-warn={(context ?? 0) >= CONTEXT_WARN_PERCENT || undefined} title={context === undefined ? undefined : t('session-context', { percent: context })}>{contextWord(a)}</span>
      {cell('task', task?.task && [task.taskId, visible(plain(task.task, 160))].filter(Boolean).join(' '))}
      {cell('model', model || kindWords(agentKind(a)), [model, visible(plain(a.effort ?? '', 24))].filter(Boolean).join(' · ') || undefined)}
      {cell('machine', machine && visible(machine))}
      {cell('cpu', a.resources && !a.closed ? cpuWords(a.resources.cpuPermille) : undefined)}
      {cell('files', a.git !== false && a.filesChanged ? String(a.filesChanged) : undefined, a.filesChanged ? t('changes-files', { count: a.filesChanged }) : undefined)}
    </span>
  </>;
}

const same = (prev: FaceProps & { view: ListView }, next: FaceProps & { view: ListView }) => {
  const a = prev.agent, b = next.agent;
  return prev.view === next.view && prev.unread === next.unread && prev.language === next.language && prev.age === next.age && prev.doing === next.doing
    && prev.figure === next.figure && prev.title === next.title && prev.old === next.old && prev.mail === next.mail
    && prev.number?.text === next.number?.text && prev.number?.full === next.number?.full
    && prev.role?.role === next.role?.role && prev.role?.away === next.role?.away
    && a.id === b.id && a.name === b.name && a.kind === b.kind && a.accent === b.accent
    && a.parentName === b.parentName && a.model === b.model && a.effort === b.effort
    && a.state === b.state && a.away === b.away && a.closed === b.closed && a.exitCode === b.exitCode
    && a.interrupted === b.interrupted && a.machineId === b.machineId && a.workspaceRef?.node === b.workspaceRef?.node
    && a.background === b.background && a.life === b.life && a.jobs?.running === b.jobs?.running && a.terminal === b.terminal
    && a.activity?.tool === b.activity?.tool && a.activity?.kind === b.activity?.kind
    && ((next.view !== 'detail' && next.view !== 'table') || (prev.machine === next.machine && prev.task?.taskId === next.task?.taskId && prev.task?.task === next.task?.task
      && a.plan?.done === b.plan?.done && a.plan?.total === b.plan?.total && a.resources?.atMs === b.resources?.atMs
      && a.branch === b.branch && a.filesChanged === b.filesChanged && a.git === b.git))
    && a.session === b.session && a.skipsPermissions === b.skipsPermissions && a.resumePermissionReason === b.resumePermissionReason;
};

export const AgentFace = memo(function AgentFace({ view, ...face }: FaceProps & { view: ListView }) {
  return view === 'line' ? <LineFace {...face} /> : view === 'card' ? <CardFace {...face} /> : view === 'detail' ? <DetailFace {...face} /> : view === 'tiles' ? <TileFace {...face} /> : view === 'table' ? <TableFace {...face} /> : <ClassicFace {...face} />;
}, same);
