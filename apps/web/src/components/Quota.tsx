import { createContext, Fragment, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import * as Dialog from '@radix-ui/react-dialog';
import { t } from '../i18n';
import type { AgentTileModel } from '../model';
import { visible } from '../net/hidden';
import { ago } from '../net/time';
import { CONTEXT_WARN_PERCENT, contextLabel, elapsedShort, shortCount } from './sessionChoice';
import { ResetTimeline } from './ResetTimeline';
import { fullest, untilText, chipFor, machineKeyOf, quotaView, resetsText, resetShortText, resetAtText, startHint, toolName, windowLabel, type QuotaBar, type QuotaObs, CRITICAL_PERCENT } from '../net/quota';
import { agentKindOf } from '../net/fleet';
import { AgentUseBreakdown } from './AgentUse';
import { Icon } from './Icon';
import { AgentAvatar, Button, Tag } from './kit';
import { QuotaRingDetails, QuotaRings, RING_WINDOWS } from './QuotaRings';
import { planName, plansOf, rememberFolds, type Plan } from '../net/quotaPlans';
import { allowMerging, setAccountWord, useAccountWords } from '../net/accountWords';
import type { MachineModel } from '../net/view';
import { useQuotaViewAccess, type QuotaViewAccess, type GroupWord } from '../net/quotaView';
import type { QuotaView } from '../net/quota';

// ADR-0091: the plan limits of subscription tools. One provider holds the observations and the ONE clock all of it reads (it ticks
// at most every 30 s; no row has a timer), so the Usage panel, a card chip and the start hint always agree. Without a provider there
// are no observations and nothing is drawn. No money anywhere.
const TICK_MS = 30_000;
const NO_MACHINES: readonly MachineModel[] = [];
const NO_GROUP_WORDS: readonly GroupWord[] = [];
interface QuotaValue { obs: readonly QuotaObs[]; machines: ReadonlyMap<string, string>; now: number }
const Ctx = createContext<QuotaValue>({ obs: [], machines: new Map(), now: 0 });

// `fixedNow`: a clock that never moves, for the gallery, so a capture of it says the same times every run.
export function QuotaProvider({ obs, machines, children, fixedNow }: { obs: readonly QuotaObs[]; machines: ReadonlyMap<string, string>; children: ReactNode; fixedNow?: number }) {
  const [now, setNow] = useState(() => fixedNow ?? Date.now());
  useEffect(() => {
    if (obs.length === 0 || fixedNow !== undefined) return;
    setNow(Date.now());
    const id = setInterval(() => setNow(Date.now()), TICK_MS);
    return () => clearInterval(id);
  }, [obs.length === 0, fixedNow]);
  const value = useMemo(() => ({ obs, machines, now }), [obs, machines, now]);
  return <Ctx.Provider value={value}>{children}</Ctx.Provider>;
}
export const useQuota = (): QuotaValue => useContext(Ctx);

/** "Limit 82 %" on an agent's card or row, only from 80 percent and only for a fresh observation; amber, stronger from 95 percent, on the
 *  kit's own amber ground: a see-through one let a row's grey in and left the words at 4.1:1 in Light.
 *  `fit`: "82 %" without the word until the nearest `@container` (an Agents-list row) is 16rem wide; never the sign alone: the percentage
 *  is what tells it from other signs (#945; an agent that acts without asking is a red bolt, NoAskBadge).
 *  `tight`: both forms, and the card says which one shows (home.css, a narrow Working card: t-18572).
 *  `figure`: the percentage alone in its amber frame, for the Table's narrow cell; the words are its tooltip and its name for a screen reader. */
export function LimitChip({ agent, compact, fit, tight, figure }: { agent: AgentTileModel; compact?: boolean; fit?: boolean; tight?: boolean; figure?: boolean }) {
  const { obs, now } = useQuota();
  const chip = useMemo(() => (obs.length ? chipFor(agent, obs, now) : undefined), [agent, obs, now]);
  if (!chip || agent.closed) return null; // a closed agent uses nothing more of the plan
  const full = `${t('quota-chip-title', { kind: toolName(agentKindOf(agent)), what: windowLabel(chip.window), percent: chip.percent })}${chip.resetsAtMs > now ? ` ${resetsText(chip.resetsAtMs, now)}` : ''}`;
  const tone = chip.level === 'critical' ? 'border-needs-you bg-tint-needs font-semibold text-needs-you' : 'border-needs-you/60 text-needs-you';
  return <span role="img" aria-label={full} title={full} className={`ide-chip w-fit flex-none justify-self-start ${tone} ${compact ? 'text-xs' : ''} ${fit ? 'self-start px-1.5 @3xs:px-2' : figure ? 'self-center px-1' : 'self-center'}`} data-level={chip.level}>
    {!figure && <Icon name="warn" className="size-3.5" />}
    {!figure && <span aria-hidden data-limit-word={tight ? '' : undefined} className={fit ? 'hidden @3xs:inline' : undefined}>{t('quota-chip', { percent: chip.percent })}</span>}
    {(fit || figure || tight) && <span aria-hidden data-limit-short={tight ? '' : undefined} className={fit ? '@3xs:hidden' : undefined}>{t('quota-chip-short', { percent: chip.percent })}</span>}
  </span>;
}

/** A hint in the start window for the chosen kind on the chosen machine: from 95 percent, with the reset time. It never blocks the start. */
export function StartLimitHint({ tool, machineId }: { tool: string; machineId: string }) {
  const { obs, now } = useQuota();
  const hint = useMemo(() => (obs.length && tool ? startHint(tool, machineId, obs, now) : undefined), [tool, machineId, obs, now]);
  if (!hint || hint.percent < CRITICAL_PERCENT) return null;
  return <p role="note" className="m-0 text-xs text-needs-you" data-quota-hint>
    {t('quota-hint', { kind: toolName(tool), what: windowLabel(hint.window), percent: hint.percent })}
    {hint.resetsAtMs > now ? ` ${resetsText(hint.resetsAtMs, now)}` : ''}
  </p>;
}

function Bar({ b, now, shortReset }: { b: QuotaBar; now: number; shortReset?: boolean }) {
  const where = `${visible(b.machine)}, `;
  const label = windowLabel(b.window);
  const reset = b.resetsAtMs > 0 ? resetAtText(b.resetsAtMs, now) : undefined;
  const observed = t('quota-observed', { when: ago(now - b.ageMs, now) });
  if (b.state === 'reset') {
    return <li className="grid gap-0.5 py-1.5" data-state="reset">
      <div className="flex min-w-0 flex-wrap items-baseline gap-x-2 gap-y-0.5"><span className="min-w-0 flex-[1_1_auto]">{label}</span><span className="kit-tag flex-none">{t('quota-reset')}</span></div>
      <p className="m-0 flex flex-wrap gap-x-2 text-xs text-muted">
        <span>{reset ? t('quota-reset-note', { when: reset }) : t('quota-reset-unknown')}</span>
        <span className="max-w-full">{observed}</span></p>
    </li>;
  }
  const percent = b.percent ?? 0;
  const stale = b.state === 'stale';
  const warning = percent === 100 ? 'text-danger border-danger bg-danger/15 font-semibold'
    : `text-needs-you ${b.level === 'critical' ? 'border-needs-you bg-tint-needs font-semibold' : 'border-needs-you/60'}`;
  const fill = stale ? 'bg-unknown' : percent === 100 ? 'bg-danger' : b.level === 'normal' ? 'bg-accent' : 'bg-needs-you';
  const value = t(!stale && percent === 100 ? 'quota-used-up-percent' : 'quota-percent', { percent });
  const text = stale ? `${value}, ${t('quota-stale')}` : value;
  return <li className="grid gap-1 py-1.5" data-state={b.state} data-level={b.level}>
    {/* t-10295: when the window's name and its limit do not fit on one line (a narrow card, a large zoom), the limit wraps under the
        name rather than over it: the name's basis is its own width (auto, not flex-1's 0), so the row wraps before the name would
        shrink under the limit. */}
    <div className="flex min-w-0 flex-wrap items-baseline gap-x-2 gap-y-0.5">
      <span className="min-w-0 flex-[1_1_auto]">{label}</span>
      {stale && <span className="kit-tag flex-none">{t('quota-stale')}</span>}
      {!stale && b.level !== 'normal' && <span className={`flex-none rounded-xs border px-1.5 text-xs whitespace-nowrap ${warning}`}>{percent === 100 ? value : t('quota-chip', { percent })}</span>}
      {(stale || b.level === 'normal') && <span className="flex-none text-xs whitespace-nowrap text-muted">{value}</span>}
    </div>
    <span role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={percent} aria-valuetext={text} aria-label={`${where}${toolName(b.tool)}, ${label}`} className="relative block h-1.5 w-full overflow-hidden rounded-full border border-line bg-surface-2">
      <span className={`absolute inset-y-0 start-0 rounded-full ${fill}`} style={{ width: `${percent === 0 ? 0 : Math.max(percent, 2)}%` }} />
    </span>
    <p className="m-0 flex flex-wrap gap-x-2 text-xs text-muted">
      {b.resetsAtMs > now ? <span title={shortReset ? resetsText(b.resetsAtMs, now) : undefined}>{shortReset
        ? t('quota-resets-at', { when: resetShortText(b.resetsAtMs, now) }) : resetsText(b.resetsAtMs, now)}</span> : t('quota-reset-unknown')}
      {stale ? <span title={t('quota-stale-note')}><span aria-hidden="true">{t('quota-stale-short')}</span><span className="sr-only">{t('quota-stale-note')}</span></span>
        : <span className="max-w-full">{observed}</span>}
    </p>
  </li>;
}

/** Groups supplied by fixed gallery or test data in place of a hub read. */
export const QuotaGroupWordsContext = createContext<readonly GroupWord[] | undefined>(undefined);

const WORDS_FOR_MS = 60_000;
let wordsRead: { access: QuotaViewAccess; at: number; words: Promise<GroupWord[]> } | undefined;

export function useQuotaGroupWords(): readonly GroupWord[] {
  const given = useContext(QuotaGroupWordsContext);
  const access = useQuotaViewAccess();
  const [kept, setKept] = useState<{ access: QuotaViewAccess; words: readonly GroupWord[] }>();
  useEffect(() => {
    if (given || !access?.groups) return;
    let live = true;
    const at = Date.now();
    if (!wordsRead || wordsRead.access !== access || at - wordsRead.at > WORDS_FOR_MS) {
      wordsRead = { access, at, words: access.groups().catch(() => []) };
    }
    void wordsRead.words.then((words) => { if (live) setKept({ access, words }); });
    return () => { live = false; };
  }, [access, given]);
  return given ?? (kept && kept.access === access ? kept.words : NO_GROUP_WORDS);
}

/**
 * The plans for the owner's cards: machines folded by their readings and the owner's words (ADR-0156 Amendment A). It also remembers,
 * for this visit only, which machines shared a card, so a machine that stops matching says so instead of silently leaving.
 */
export function useAccountPlans(view: QuotaView, words: readonly GroupWord[], fleet: readonly AgentTileModel[], known: readonly MachineModel[], now: number): Plan[] {
  const accounts = useAccountWords();
  const was = useRef<ReadonlyMap<string, readonly string[]>>(new Map());
  const plans = useMemo(() => plansOf(view, words, fleet, known, { words: accounts, now, was: was.current }), [view, words, fleet, known, accounts, now]);
  useEffect(() => { was.current = rememberFolds(was.current, plans); }, [plans]);
  return plans;
}

/**
 * A card that holds several machines of one account (ADR-0156 Amendment A): which machines, why they are one card, each machine's own
 * reading one expansion away, and the owner's two statements. The machines the owner confirmed are told apart from those that joined by
 * their readings, which leave when those stop agreeing. Display only: the buttons keep a word in this window's settings.
 */
function FoldedMachines({ plan, now, shortReset }: { plan: Plan; now: number; shortReset?: boolean }) {
  const folded = plan.folded ?? [];
  const confirmed = plan.confirmed ?? [];
  const joined = folded.filter((f) => !confirmed.includes(f.machine.id));
  const names = (list: readonly { machine: { name: string } }[]) => list.map((f) => visible(f.machine.name)).join(', ');
  const machines = folded.map((f) => f.machine.id);
  return <div className="grid min-w-0 gap-1 text-xs text-muted" data-quota-folded={plan.foldedBy}>
    <p className="m-0 wrap-anywhere">{t('quota-also-on', { count: folded.length, machines: names(folded) })}</p>
    <p className="m-0">{confirmed.length >= 2 ? t('quota-fold-why-owner') : t('quota-fold-why-readings')}</p>
    {confirmed.length >= 2 && joined.length > 0 && <p className="m-0 wrap-anywhere">{t('quota-fold-joined', { count: joined.length, machines: names(joined) })}</p>}
    {plan.differs && <p className="m-0" data-state="differs">{t('quota-fold-differs')}</p>}
    <details className="min-w-0">
      <summary className="touch-row min-h-7 cursor-pointer py-1">{t('quota-fold-each')}</summary>
      <ul className="m-0 mt-1 grid list-none gap-2 p-0">
        {folded.map((f) => <li key={f.machine.id} className="min-w-0">
          <strong className="block truncate font-medium text-ink" title={visible(f.machine.name)}>{visible(f.machine.name)}</strong>
          {f.windows.length === 0 ? <span>{t('quota-no-reading')}</span> : <ul className="m-0 list-none divide-y divide-line p-0">
            {f.windows.map((b) => <Bar key={b.key} b={b} now={now} shortReset={shortReset} />)}
          </ul>}
        </li>)}
      </ul>
    </details>
    <div className="flex flex-wrap gap-2">
      {confirmed.length < machines.length && <Button size="sm" variant="secondary" className="h-auto! min-h-7 whitespace-normal! py-1 text-start" onClick={() => setAccountWord(plan.tool, machines, 'one')}>{t('quota-fold-confirm')}</Button>}
      <Button size="sm" variant="secondary" className="h-auto! min-h-7 whitespace-normal! py-1 text-start" onClick={() => setAccountWord(plan.tool, machines, 'apart')}>{t('quota-fold-apart')}</Button>
    </div>
  </div>;
}

export function QuotaPlanCard({ plan, now, current, showAgents, shortReset }: { plan: Plan; now: number; current?: boolean; showAgents?: boolean; shortReset?: boolean }) {
  const name = visible(planName(plan));
  const kind = toolName(plan.tool);
  const offline = plan.machines.every((m) => m.online === false);
  const latestSeen = Math.max(0, ...plan.machines.map((m) => m.lastSeenMs));
  const otherWindows = plan.windows.filter((b) => !RING_WINDOWS.some((window) => window === b.window));
  // On the card surface, as Home's tiles are (ADR-0024 Amendment B S5): the main area's cards step off its surface, and a theme's card
  // colours reach the plans too.
  return <article className={`grid min-w-0 content-start gap-2 rounded-m border bg-card px-4 py-3 text-card-ink ${current ? 'border-accent' : 'border-card-line'}`} data-quota-plan data-offline={offline || undefined} aria-current={current || undefined}>
    <header className="flex min-w-0 flex-wrap items-baseline gap-2">
      <strong className="block truncate font-medium" title={kind}>{kind}</strong>
      {plan.group && <Tag>{t('quota-group-label', { group: name })}</Tag>}
      {!plan.folded && <ul className="m-0 flex list-none flex-wrap gap-x-2 gap-y-1 p-0 text-xs text-muted" aria-label={t('shell-place-machines')}>
        {plan.machines.map((m) => <li className="min-w-0 wrap-anywhere" dir="auto" key={m.id}>{visible(m.name)}</li>)}
      </ul>}
    </header>
    {plan.folded ? <FoldedMachines plan={plan} now={now} shortReset={shortReset} /> : (
      <>
        {plan.split && !plan.apart && <p className="m-0 text-xs text-muted wrap-anywhere" data-quota-split>{t('quota-fold-split', { machines: plan.split.names.map(visible).join(', ') })}</p>}
        {plan.apart && <div className="flex min-w-0 flex-wrap items-center gap-2 text-xs text-muted" data-quota-apart>
          <span className="min-w-0 wrap-anywhere">{t('quota-fold-kept-apart', { machines: plan.apart.names.map(visible).join(', ') })}</span>
          <Button size="sm" variant="secondary" className="h-auto! min-h-7 whitespace-normal! py-1 text-start" onClick={() => allowMerging(plan.tool, plan.apart?.machines[0] ?? '')}>{t('quota-fold-undo')}</Button>
        </div>}
      </>
    )}
    {offline ? <p className="m-0 text-xs text-muted">{latestSeen > 0
      ? t('shell-usage-not-seen', { when: ago(latestSeen, now) }) : t('shell-usage-not-seen-yet')}</p>
      : <div className="flex min-w-0 items-start gap-3">
        <ul className="m-0 grid min-w-0 flex-1 list-none gap-1 p-0">
          {RING_WINDOWS.map((window) => {
            const bar = plan.windows.find((b) => b.window === window);
            return bar ? <Bar key={window} b={bar} now={now} shortReset={shortReset} /> : (
              <li key={window} className="flex flex-wrap items-baseline justify-between gap-x-2 py-1.5">
                <span>{windowLabel(window)}</span><span className="text-xs text-muted">{t('quota-no-reading')}</span>
              </li>
            );
          })}
          {otherWindows.map((b) => <Bar key={b.key} b={b} now={now} shortReset={shortReset} />)}
        </ul>
      </div>}
    {showAgents && <div className="flex flex-wrap items-center gap-1 text-xs text-muted">
      {plan.agents.slice(0, 4).map((a) => <AgentAvatar key={a.id} agentId={a.id} accent={a.accent} kind={agentKindOf(a)} size="s" label={a.name} />)}
      <span>{t('usage-agents', { count: plan.agents.length })}</span>
    </div>}
  </article>;
}

function useAgentWindows(agent: AgentTileModel) {
  const { obs, machines, now } = useQuota();
  const node = machineKeyOf(agent);
  const kind = agentKindOf(agent);
  const windows = useMemo(() => quotaView(obs.filter((o) => o.machineId === node && o.tool === kind), [], machines, now)
    .tools[0]?.machines[0]?.bars ?? [], [obs, node, kind, machines, now]);
  return { windows, now, machines, node };
}

/** t-11614 slice 2 (M6): what the chat bar says of the conversation (context, tokens, how long it runs), first in the usage dialog, so a
 *  frame without the bar (the phone) still has it. Nothing when the agent reports none of it. */
// The row's parts; the context is marked high at the meter's own mark, so it reads in the risk tone as the meter and the phone's
// subtitle do (agent-272's N1, t-11614 slice 2).
function conversationParts(agent: AgentTileModel, now: number): { text: string; high?: boolean }[] {
  const context = contextLabel(agent.session);
  const time = !agent.closed && agent.startedMs !== undefined ? elapsedShort(Math.max(0, now - agent.startedMs)) : undefined;
  const parts: { text: string; high?: boolean }[] = [];
  if (context) parts.push({ text: t(context.key, { percent: context.percent }), high: context.percent >= CONTEXT_WARN_PERCENT });
  if (agent.tokens) parts.push({ text: t('usage-total-tokens', { count: agent.tokens, short: shortCount(agent.tokens) }) });
  if (time) parts.push({ text: t('usage-conversation-running', { time }) });
  return parts;
}

export function ConversationLine({ agent, now }: { agent: AgentTileModel; now: number }) {
  const parts = conversationParts(agent, now);
  if (parts.length === 0) return null;
  return <p className="m-0 text-sm" data-conversation-line=""><span className="font-medium">{t('usage-this-conversation')}</span>{' '}
    <span className="text-muted tabular-nums">{parts.map((part, i) => <Fragment key={i}>{i > 0 && ' · '}{part.high ? <span className="text-risk" data-context-high="">{part.text}</span> : part.text}</Fragment>)}</span></p>;
}

/** t-19506: a person who is not the owner; the hub never sends them plan limits (ADR-0091), so no page says they will come. */
export const GuestContext = createContext(false);

export function AgentQuotaDetails({ agent }: { agent: AgentTileModel }) {
  const guest = useContext(GuestContext);
  const { windows, now, machines, node } = useAgentWindows(agent);
  const others = windows.filter((b) => !RING_WINDOWS.some((window) => window === b.window));
  const none = <p className="m-0 text-xs text-muted">{t(guest ? 'quota-guest' : 'quota-no-reading')}</p>;
  if (windows.length === 0) return conversationParts(agent, now).length === 0 ? none : <div className="grid gap-3"><ConversationLine agent={agent} now={now} />{none}</div>;
  return <div className="grid gap-3">
    <ConversationLine agent={agent} now={now} />
    <p className="m-0 text-xs text-muted">{t('quota-agent-shared', { machine: visible(machines.get(node ?? '') ?? agent.machine) })}</p>
    <QuotaRingDetails windows={windows} now={now} />
    {others.length > 0 && <ul className="m-0 list-none divide-y divide-edge border-t border-edge p-0">
      {others.map((b) => <Bar key={b.key} b={b} now={now} />)}
    </ul>}
  </div>;
}

function ChatLimits({ agent }: { agent: AgentTileModel }) {
  const { windows } = useAgentWindows(agent);
  const fresh = windows.filter(b => b.state === 'fresh' && b.percent !== undefined);
  return <>
    {fresh.some(b => RING_WINDOWS.some(w => w === b.window))
      ? <span className="[&>svg]:w-5!"><QuotaRings windows={windows} /></span>
      : <Icon name="gauge" className="size-4" />}
    {fresh.slice(0, 2).map(b => <span key={b.key} className={`hidden tabular-nums @xl:inline ${(b.percent ?? 0) >= CRITICAL_PERCENT ? 'font-semibold text-ink' : ''}`}>
      {windowLabel(b.window)} {t('quota-percent', { percent: b.percent ?? 0 })}
    </span>)}
  </>;
}

type TimelineSource = { fleet: readonly AgentTileModel[]; known: readonly MachineModel[] };

// Only mount inside the open dialog. Closed panes look up one machine, never group the whole fleet.
function AgentTimeline({ fleet, known }: TimelineSource) {
  const { obs, machines, now } = useQuota();
  const view = useMemo(() => quotaView(obs, fleet, machines, now), [obs, fleet, machines, now]);
  const cards = useAccountPlans(view, useQuotaGroupWords(), fleet, known, now);
  return <ResetTimeline cards={cards} unknown={view.unknown} now={now} />;
}

export function useAgentReset(agent: AgentTileModel | undefined, fleet: readonly AgentTileModel[] | undefined, stale?: boolean) {
  const { obs, now } = useQuota();
  const node = agent && machineKeyOf(agent);
  const kind = agent && agentKindOf(agent);
  const full = useMemo(() => {
    if (!node || !kind || stale || !agent || agent.closed || agent.away || !fleet) return;
    const window = fullest(kind, node, obs, now, 0);
    // As in planWait, a reading has no account id. Never attribute it across different live logins.
    if (!window || fleet.some(other => !other.closed && machineKeyOf(other) === node && agentKindOf(other) === kind &&
      (other.account ?? '') !== (agent.account ?? ''))) return;
    return window;
  }, [node, kind, stale, agent, fleet, obs, now]);
  if (!full || !kind || !(full.resetsAtMs > now && full.resetsAtMs <= 8.64e15)) return;
  const period = windowLabel(full.window);
  return {
    detail: t('quota-chip-title', { kind: toolName(kind), what: period, percent: full.percent }) + ' ' + resetsText(full.resetsAtMs, now),
    period, percent: t('quota-percent', { percent: full.percent }),
    time: untilText(full.resetsAtMs - now), high: full.level !== 'normal',
  };
}

export function AgentResetTime({ reset }: { reset: NonNullable<ReturnType<typeof useAgentReset>> }) {
  return <span className="agent-reset" data-high={reset.high || undefined} title={reset.detail}>
    <span className="sr-only">{reset.detail}</span>
    <span aria-hidden="true"><Icon name="history" className="size-3.5" />
      <span><span className="agent-reset__period">{reset.period} </span>{reset.percent} · {reset.time}</span>
    </span>
  </span>;
}

export function AgentQuotaButton({ agent, className, summary, stale, cpuCount, timeline, control }: {
  stale?: boolean; cpuCount?: number; agent: AgentTileModel; className: string; summary?: boolean;
  timeline?: TimelineSource; control?: { open: boolean; setOpen: (open: boolean) => void };
}) {
  const { now } = useQuota();
  const reset = useAgentReset(agent, timeline?.fleet, stale);
  const [opened, setOpened] = useState<string>();
  const setOpen = (value: boolean) => setOpened(value ? agent.id : undefined);
  const context = cpuCount === undefined ? undefined : contextLabel(agent.session);
  if (agent.closed && (cpuCount === undefined || !agent.tokens && !context)) return null;
  const title = t('usage-limits-title');
  const message = [context && t(context.key, { percent: context.percent }), reset?.detail].filter(Boolean).join(' · ');
  const resources = cpuCount !== undefined && !agent.closed ? agent.resources : undefined;
  return <Dialog.Root key={agent.id} open={control?.open ?? (opened === agent.id)} onOpenChange={control?.setOpen ?? setOpen}>
    <Dialog.Trigger className={className} type="button" aria-label={message ? title + ' · ' + message : title} title={message || title}
      data-head-usage={cpuCount !== undefined ? '' : undefined} data-agent-use-figure={resources ? '' : undefined}>
      {context ? <span className="agent-context-ring" data-high={context.percent >= CONTEXT_WARN_PERCENT || undefined}>
        <svg viewBox="0 0 20 20" aria-hidden="true" className="size-4 -rotate-90 fill-none" strokeWidth="3">
          <circle cx="10" cy="10" r="8" stroke="currentColor" strokeOpacity="0.25" />
          <circle cx="10" cy="10" r="8" stroke="currentColor" pathLength="100" strokeDasharray={String(Math.min(context.percent, 100)) + ' 100'} />
        </svg><span>{t('quota-percent', { percent: context.percent })}</span>
      </span> : summary ? <ChatLimits agent={agent} /> : <Icon name="gauge" className="size-4" />}
      {reset && !control && <AgentResetTime reset={reset} />}
    </Dialog.Trigger>
    <Dialog.Portal>
      <Dialog.Overlay className="kit-overlay" />
      <Dialog.Content className={timeline && reset ? 'kit-dialog reset-dialog grid-cols-1 gap-3' : 'kit-dialog grid-cols-1 gap-3'} aria-describedby={undefined}>
        <Dialog.Title className="kit-dialog__title">{title}</Dialog.Title>
        <AgentQuotaDetails agent={stale ? { ...agent, startedMs: undefined } : agent} />
        {context && agent.session && agent.session.contextWindow > 0 && <p className="m-0 text-muted">{t('session-context-compact', {
          used: shortCount(agent.session.contextTokens), size: shortCount(agent.session.contextWindow), percent: context.percent,
        })}</p>}
        {timeline && reset && <AgentTimeline {...timeline} />}
        {resources && <div data-agent-use-breakdown=""><AgentUseBreakdown onLeave={() => (control?.setOpen ?? setOpen)(false)} name={visible(agent.name)} resources={resources} helpers={agent.helpers}
          cpuCount={cpuCount ?? 0} now={now} jobs={agent.jobs && { ...agent.jobs, machineId: agent.machineId, machine: agent.machine }} /></div>}
        <div className="flex justify-end"><Dialog.Close asChild><Button>{t('quota-details-close')}</Button></Dialog.Close></div>
      </Dialog.Content>
    </Dialog.Portal>
  </Dialog.Root>;
}

/** Plan limits in the side panel and on the phone, from the same observation and grouping model as the Usage place. */
export function QuotaSection({ fleet, machines: known = NO_MACHINES, hideEmpty }: { fleet: readonly AgentTileModel[]; machines?: readonly MachineModel[]; hideEmpty?: boolean }) {
  const { obs, machines, now } = useQuota();
  const words = useQuotaGroupWords();
  const view = useMemo(() => quotaView(obs, fleet, machines, now), [obs, fleet, machines, now]);
  const plans = useAccountPlans(view, words, fleet, known, now);
  const empty = plans.length === 0 && view.unknown.length === 0;
  const guest = useContext(GuestContext);
  if (empty && hideEmpty) return null;
  return <section className="grid gap-2" aria-label={t('usage-limits-title')}>
    <h3 className="panel-section-title">{t('usage-limits-title')}</h3>
    {empty && <p className="muted m-0 rounded-m border border-dashed border-line px-3 py-2">{t(guest ? 'quota-guest' : 'usage-limits-empty')}</p>}
    {plans.map((plan) => <QuotaPlanCard key={plan.key} plan={plan} now={now} />)}
    {view.unknown.length > 0 && <p className="m-0 text-xs text-muted" data-state="unknown">{t('quota-unknown-line', { kinds: view.unknown.map(toolName).join(', ') })}</p>}
  </section>;
}
