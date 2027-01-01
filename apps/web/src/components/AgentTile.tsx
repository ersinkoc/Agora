import { StateAvatar, useQuietWords } from './StateAvatar';
import { memo, useId } from 'react';
import { shownState } from './StateBadge';
import { t } from '../i18n';
import { useLanguage } from '../useLanguage';
import { type AgentTileModel, endedWithError, shownExitCode } from '../model';
import { lastLine, span, type GroupBy, type ProjectSpread } from '../net/fleet';
import { ProjectChip } from './ProjectMark';
import { ago } from '../net/time';
import { Icon, type IconName } from './Icon';
import { RoleBadge, StatusPill, Tag } from './kit';
import { useAgentRole } from './useAgentRole';
import { NoAskBadge, showsNoAsk } from './NoAskBadge';
import { AsksLessChip } from './AllowAlways';
import { ConfinedChip } from './Confined';
import { RunsInsideChip } from './RunsInside';
import { LimitChip } from './Quota';
import { ModelChip } from './ModelChip';
import { UnreadChip, showsUnread } from './UnreadChip';
import { NoMailChip, showsNoMail, showsWakesOnMail, WakesOnMailChip } from './NoMailChip';
import { FinishedMark, useFinishedUnseen } from './FinishedMark';
import { AgentNumber } from './AgentNumber';
import type { AgentNumberLabel } from '../net/agentNumber';
import { visible } from '../net/hidden';
import { useAgentMenu } from './agentMenu';
import { activityText } from '../net/activityText';

// What the fleet console adds to a tile: where it is drawn (the group already names the machine or the project, so the tile names the
// other one), what the agent asks for, and the time. Without it the tile is the plain one of the gallery.
export interface TileContext {
  group: GroupBy;
  ask?: string; // what the agent asks permission for, when it waits on a request
  // t-5391 (UI round 9, C): a request card on the page already says what it asks, so the tile says only its state: no line at all,
  // not its ask and not its terminal's last line (often the same question).
  carded?: boolean;
  now?: number;
  /** t-5483: the window's link is not live: a running agent's state is as last known, so no "for how long" (an ended one keeps when). */
  stale?: boolean;
  same?: ProjectSpread; // the project is open on more than one machine (net/fleet.ts, `sharedAcross`)
  number?: AgentNumberLabel; // its number after its name (t-2346; `net/agentNumber.ts`, worked out over the tiles shown)
  // t-4358 (UI round 4): the window shell's Home draws the frame's short card: who and its state, one line of what it does, then its
  // machine and project as two tags (and only the signs that warn: acting without asking, a plan near its limit).
  short?: boolean;
  // ADR-0024 Amendment D, move 4 (t-12121): Home's Working card. Who it is, where (machine · project), what it does now in a mono inset,
  // its model · effort, and its state's word with how long it has worked; the signs that warn stay. A progress line only while it reports a
  // plan (t-12306, ADR-0161 Amendment A): steps done of all, never invented.
  working?: boolean;
}

// The one line that says what the agent is doing, from what the window has: what it asks for; else what a working agent reports it is
// doing (ADR-0161, t-4699: "Editing src/auth.rs"; a live window's preview is always empty, net/view.ts); else the last line of its
// terminal when it has a preview; else why it stopped. Nothing is made up: with none of these the tile has no line.
function activity(a: AgentTileModel, ctx: TileContext): string {
  const line = lastLine(a.preview);
  if (ctx.carded && a.state === 'needs-you' && !a.closed) return '';
  if (ctx.ask && a.state === 'needs-you' && !a.closed) return t('fleet-tile-asks', { what: ctx.ask });
  if (a.activity && a.state === 'working' && !a.closed) return activityText(a.activity);
  if (line && !a.closed) return line;
  if (a.interrupted) return t(a.interrupted.reasonKey ?? (a.interrupted.stillRunning ? 'interrupted-running' : 'fleet-tile-stopped'));
  // The badge already says it ended with an error; the line adds what the badge does not: the exit code.
  if (endedWithError(a)) { const code = shownExitCode(a); return code === undefined ? '' : t('fleet-exit-code', { code }); }
  return line;
}

// The kind the avatar's letter comes from: what the node reported, else the first part of the generated name ("claude · amber").
export const kindOf = (a: { kind?: string; name: string }): string => a.kind || a.name.split(' · ')[0] || '?';

// Keep a shared number's machine on its own line. Only that prefix may shrink, never the number.
function HomeIdentity({ name, number }: { name: string; number?: AgentNumberLabel }) {
  const title = visible(name);
  return <span className="tile__identity">
    <span className="tile__name" title={title}>{title}</span>
    <AgentNumber fit label={number} />
  </span>;
}

// Who it is and how it is: the avatar (its colour lives here, never on an edge of the tile) in its state's ring (ADR-0024 Amendment B, K4),
// the name, and the state as a pill. Failed is the red pill with a cross in a ring (ADR-0102).
function Head({ agent, failed, number, short }: { agent: AgentTileModel; short?: boolean; failed: boolean; number?: AgentNumberLabel }) {
  const role = useAgentRole(agent.id);
  const quiet = useQuietWords(agent);
  return (
    <span className="tile__head">
      <StateAvatar agent={agent} size="m" role={role} />
      {short ? <HomeIdentity name={agent.name} number={number} /> :
        <span className="tile__name">{visible(agent.name)}{number && ' '}<AgentNumber label={number} /></span>}
      <FinishedMark agentId={agent.id} />
      <StatusPill state={shownState(agent).state} label={quiet ?? shownState(agent).short} failed={failed} ringed />
    </span>
  );
}

// t-11062: a Home card's team role, the first tag of its foot (as on the Board's cards); in the head it pushed the state to a second line.
function TileRole({ id }: { id: string }) {
  const role = useAgentRole(id);
  return role ? <RoleBadge {...role} className="role-badge--tag" /> : null;
}

function Tile({ agent, onOpen, context }: { agent: AgentTileModel; onOpen?: (id: string) => void; context?: TileContext }) {
  useLanguage();
  const failed = endedWithError(agent);
  // The same word as the pill, so the tile's name holds what it shows, and the finished mark's words while it has one.
  const quiet = useQuietWords(agent);
  const stateWord = failed ? t('fleet-failed') : quiet ?? shownState(agent).word ?? t(`state-${agent.state}`);
  const unseen = useFinishedUnseen(agent.id);
  const menu = useAgentMenu('row')(agent);
  const role = useAgentRole(agent.id);
  const facts = useId();
  const free = showsNoAsk(agent);
  const said = unseen ? `${stateWord}, ${t('finished-unseen')}` : stateWord;
  const reason = agent.interrupted?.reasonKey;
  if (!context) {
    return (
      <button
        type="button"
        aria-describedby={reason ? facts : undefined}
        className={`tile tile--${failed ? 'failed' : agent.state}`}
        onClick={() => onOpen?.(agent.id)} {...menu}
        aria-label={`${visible(agent.name)}, ${said}${free ? `, ${t('agent-does-not-ask')}` : ''}${showsUnread(agent) ? `, ${t('agent-unread', { count: agent.unreadMessages ?? 0 })}` : ''}${showsNoMail(agent) ? `, ${t('agent-no-mail')}` : ''}${showsWakesOnMail(agent) ? `, ${t('agent-wakes-on-mail')}` : ''}`}
      >
        <Head agent={agent} failed={failed} />
        {reason && <span id={facts} className="muted">{t(reason)}</span>}
        <RunsInsideChip agent={agent} nested />
        <NoAskBadge agent={agent} nested />
        <AsksLessChip agent={agent} nested />
        <ConfinedChip agent={agent} nested />
        <UnreadChip agent={agent} nested />
        <NoMailChip agent={agent} nested />
        <WakesOnMailChip agent={agent} nested />
        <span className="muted">
          {t('agent-on-machine', { machine: visible(agent.machine) })} · {t('agent-workspace', { name: visible(agent.workspace) })}
        </span>
        {agent.parentName ? <span className="muted" data-helper-mark=""><Icon name="helper" className="me-0.5 inline size-3 align-[-0.125em] rtl:-scale-x-100" />{t('helper-started-by', { name: visible(agent.parentName) })}</span> : null}
        {agent.preview ? <span className="tile__preview" aria-hidden="true">{visible(agent.preview)}</span> : null}
      </button>
    );
  }
  const line = activity(agent, context);
  if (context.working) {
    const where = [agent.machine, agent.project || agent.workspace].filter(Boolean).map((x) => visible(x as string)).join(' · ');
    const brain = [agent.model, agent.effort].filter(Boolean).map((x) => visible(x as string)).join(' · ');
    const plan = agent.state === 'working' && !agent.closed ? agent.plan : undefined;
    const worked = context.now !== undefined && agent.since && !context.stale ? span(context.now - agent.since) : undefined;
    return (
      <button
        type="button"
        className={`tile tile--work tile--${failed ? 'failed' : agent.state}${agent.closed ? ' tile--closed' : ''}`} data-working-card=""
        // The label names it; what it does now, its model and how long are read after it (the label replaces the button's content).
        aria-describedby={[line && `${facts}-line`, plan && `${facts}-plan`, brain && `${facts}-brain`, `${facts}-when`].filter(Boolean).join(' ')}
        onClick={() => onOpen?.(agent.id)} {...menu}
        aria-label={t('fleet-open-for', { name: `${visible(agent.name)}, ${said}${free ? `, ${t('agent-does-not-ask')}` : ''}${showsUnread(agent) ? `, ${t('agent-unread', { count: agent.unreadMessages ?? 0 })}` : ''}${showsNoMail(agent) ? `, ${t('agent-no-mail')}` : ''}${showsWakesOnMail(agent) ? `, ${t('agent-wakes-on-mail')}` : ''}` })}
      >
        <span className="tile__head tile__head--work">
          {/* The kind's mark on its tinted tile in its state's ring (ADR-0024 Amendment D decision 6: from 32 px the ring stays). */}
          <StateAvatar agent={agent} size="l" role={role} />
          <span className="tile__who">
            <HomeIdentity name={agent.name} number={context.number} />
            {where && <span className="tile__sub">{where}</span>}
          </span>
          <FinishedMark agentId={agent.id} />
        </span>
        {line ? <span id={`${facts}-line`} className="tile__activity tile__activity--one" dir="auto">{visible(line)}</span> : null}
        {plan ? (
          <span id={`${facts}-plan`} className="tile__plan" role="img" aria-label={t('fleet-tile-plan-said', { done: plan.done, total: plan.total })}>
            <span className="tile__plan-bar"><span className="tile__plan-done" style={{ width: `${(plan.done / plan.total) * 100}%` }} /></span>
            <span className="tile__plan-count">{t('fleet-tile-plan', { done: plan.done, total: plan.total })}</span>
          </span>
        ) : null}
        <span className="tile__signs">
          <TileRole id={agent.id} />
          <NoAskBadge agent={agent} nested />
          <LimitChip agent={agent} tight />
        </span>
        {/* The state's word stays where it was shown (decision 6), quiet, beside how long it has been so. */}
        <span className="tile__meta">
          <span id={`${facts}-brain`} className="tile__brain">{brain}</span>
          <span id={`${facts}-when`} className="tile__when" title={worked && !quiet ? t('fleet-tile-state-for', { state: stateWord, time: worked }) : undefined}>{worked && !quiet ? `${stateWord} · ${worked}` : stateWord}</span>
        </span>
      </button>
    );
  }
  if (context.short) {
    return (
      <button
        type="button"
        className={`tile tile--short tile--${failed ? 'failed' : agent.state}${agent.closed ? ' tile--closed' : ''}`}
        onClick={() => onOpen?.(agent.id)} {...menu}
        aria-label={t('fleet-open-for', { name: `${visible(agent.name)}, ${said}${free ? `, ${t('agent-does-not-ask')}` : ''}${showsUnread(agent) ? `, ${t('agent-unread', { count: agent.unreadMessages ?? 0 })}` : ''}${showsNoMail(agent) ? `, ${t('agent-no-mail')}` : ''}${showsWakesOnMail(agent) ? `, ${t('agent-wakes-on-mail')}` : ''}` })}
      >
        <Head short agent={agent} failed={failed} number={context.number} />
        {line ? <span className="tile__line" dir="auto">{visible(line)}</span> : null}
        <span className="tile__foot">
          <TileRole id={agent.id} />
          <NoAskBadge agent={agent} nested />
          <LimitChip agent={agent} />
          <Tag><span className="tile__where">{visible(agent.machine)}</span></Tag>
          {(agent.project || agent.workspace) && <Tag><span className="tile__where">{visible(agent.project || agent.workspace)}</span></Tag>}
        </span>
      </button>
    );
  }
  // Where it is, as grey tags: the side the group does not already name, then the branch.
  const machine: Fact = { icon: 'machine', text: agent.machine };
  const folder: Fact = { icon: 'folder', text: agent.project || agent.workspace };
  const branch: Fact = { icon: 'branch', text: agent.branch, mono: true };
  const where = context.group === 'machine' ? [folder, branch] : context.group === 'project' ? [machine, branch] : [machine, folder, branch];
  const changed = agent.filesChanged ?? 0;
  const when = context.now === undefined ? undefined
    : agent.closed ? (agent.endedMs || agent.since ? t('fleet-tile-ended', { when: ago((agent.endedMs || agent.since) as number, context.now) }) : undefined)
      : agent.since && !context.stale ? { text: span(context.now - agent.since), title: t('fleet-tile-state-for', { state: stateWord, time: span(context.now - agent.since) }) } : undefined;
  return (
    <button
      type="button"
      aria-describedby={reason ? facts : undefined}
      className={`tile tile--compact tile--${failed ? 'failed' : agent.state}${agent.closed ? ' tile--closed' : ''}`}
      onClick={() => onOpen?.(agent.id)} {...menu}
      aria-label={t('fleet-open-for', { name: `${visible(agent.name)}, ${said}${free ? `, ${t('agent-does-not-ask')}` : ''}${showsUnread(agent) ? `, ${t('agent-unread', { count: agent.unreadMessages ?? 0 })}` : ''}${showsNoMail(agent) ? `, ${t('agent-no-mail')}` : ''}${showsWakesOnMail(agent) ? `, ${t('agent-wakes-on-mail')}` : ''}` })}
    >
      <Head agent={agent} failed={failed} number={context.number} />
      {line ? <span id={reason ? facts : undefined} className="tile__activity" dir="auto">{visible(line)}</span> : null}
      <span className="tile__foot">
        <RunsInsideChip agent={agent} nested />
        <NoAskBadge agent={agent} nested />
        <AsksLessChip agent={agent} nested />
        <ConfinedChip agent={agent} nested />
        <UnreadChip agent={agent} nested />
        <NoMailChip agent={agent} nested />
        <WakesOnMailChip agent={agent} nested />
        <LimitChip agent={agent} />
        <ModelChip agent={agent} nested />
        {context.same && <ProjectChip spread={context.same} />}
        {where.filter((x) => x.text).map((x) => <Tag key={x.icon} mono={x.mono}><Icon name={x.icon} className="size-3" /><span className="tile__where">{visible(x.text ?? '')}</span></Tag>)}
        {changed > 0 ? <Tag>{t('changes-files', { count: changed })}</Tag> : null}
        {typeof when === 'string' ? <span className="tile__when">{when}</span> : when ? <span className="tile__when" title={when.title}><Icon name="clock" className="size-3" />{when.text}</span> : null}
      </span>
    </button>
  );
}

type Fact = { icon: IconName; text?: string; mono?: boolean };

// A tile is redrawn only when what it shows changed: with hundreds of them, a filter or a regrouping redraws the ones that come or go,
// not the ones that stay. `context` is a new object on every render of the console, so it is compared by its parts, by all it holds and not
// by a list written here (t-18968): a part nobody thought of then draws a tile once too often, never an older state. The number's label is
// made anew with the list, so it is compared by its words.
function sameContext(a: TileContext | undefined, b: TileContext | undefined): boolean {
  if (!a || !b) return a === b;
  for (const key of new Set([...Object.keys(a), ...Object.keys(b)]) as Set<keyof TileContext>) {
    if (key === 'number' ? a.number?.text !== b.number?.text || a.number?.full !== b.number?.full : a[key] !== b[key]) return false;
  }
  return true;
}
export const AgentTile = memo(Tile, (a, b) => a.agent === b.agent && a.onOpen === b.onOpen && sameContext(a.context, b.context));
