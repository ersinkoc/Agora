// Usage (t-3703, agent-199's part of the shell; agent-197's frames `usage` and `usageProject`): the plans and the projects in the second
// area; All plans, or the chosen project, in the main area. Plan limits are only what the tools reported (ADR-0091); tokens are since
// each agent started; no money. The word is "plan", never "route".
import { SideHead } from '../../sideHead';
import { useScrollFocus } from '../../../components/useScrollFocus';
import { useContext, useEffect, useMemo, useState } from 'react';
import { t } from '../../../i18n';
import { Icon } from '../../../components/Icon';
import * as Dialog from '../../../components/kit/Dialog';
import { ResetTimeline, firstReset } from '../../../components/ResetTimeline';
import { Button, AgentAvatar, EmptyState, FilterField, ListRow, Pill, Tag, Tile } from '../../../components/kit';
import { GuestContext, QuotaPlanCard, useAccountPlans, useQuota, useQuotaGroupWords } from '../../../components/Quota';
import { shortCount } from '../../../components/sessionChoice';
import { visible } from '../../../net/hidden';
import { quotaView, untilText, resetShortText, resetsText, toolName, windowLabel, WARN_PERCENT, type QuotaBar } from '../../../net/quota';
import { routeStateKey, routeTone, useQuotaViewAccess, type ProjectQuotaView } from '../../../net/quotaView';
import { duration } from '../../../net/time';
import { agentKindOf } from '../../../net/fleet';
import { usageView } from '../../../net/usageView';
import type { Place, PlaceProps } from '../../place';
import { fullestContext, matches, planName, planOffline, plansOf, planWarns, projectsOf, warningPlans, type Plan, type UsageProject } from './plans';
import { PlanChips } from './PlanChips';
import { DefaultLoginsSection } from '../../../components/DefaultLogins';
import './usage.css';

function usePlans(state: Pick<PlaceProps['state'], 'fleet' | 'machines'>) {
  const { obs, machines: names, now } = useQuota();
  const words = useQuotaGroupWords();
  const view = useMemo(() => quotaView(obs, state.fleet, names, now), [obs, names, now, state.fleet]);
  // `plans` stays per machine (the project's chips); `cards` folds the machines of one account (ADR-0156 Amendment A) for everything the
  // person only reads: the cards, the warning count, the status bar and More's plan fact, so one login is one line there too.
  const plans = useMemo(() => plansOf(view, words, state.fleet, state.machines), [view, words, state.fleet, state.machines]);
  const cards = useAccountPlans(view, words, state.fleet, state.machines, now);
  return { plans, cards, view, now };
}

export function ResetButton({ state }: Pick<PlaceProps, 'state'>) {
  const { cards, view, now } = usePlans(state);
  const first = firstReset(cards, now);
  const time = first && untilText(first.bar.resetsAtMs - now);
  // t-19506: a guest gets no plan limits (ADR-0091), so with none there is no timeline to open; the owner with none keeps the button.
  const guest = useContext(GuestContext);
  if (guest && cards.length === 0) return null;
  const title = first && time ? t('reset-next-button', {
    name: visible(planName(first.plan)), tool: toolName(first.plan.tool), time, when: resetShortText(first.bar.resetsAtMs, now),
  }) : t('reset-title');
  return <Dialog.Root>
    <Dialog.Trigger type="button" className="ide-chip reset-trigger" data-reset-open="" title={title} aria-label={title}>
      <Icon name="history" /><span className="shell-top__label">{time ? t('reset-short', { time }) : t('reset-title')}</span>
    </Dialog.Trigger>
    <Dialog.Portal>
      <Dialog.Overlay className="kit-overlay" />
      <Dialog.Content className="kit-dialog reset-dialog" aria-describedby={undefined}>
        <Dialog.Title className="sr-only">{t('reset-title')}</Dialog.Title>
        <ResetTimeline cards={cards} unknown={view.unknown} now={now} />
        <Dialog.Close asChild><Button className="reset-close">{t('quota-details-close')}</Button></Dialog.Close>
      </Dialog.Content>
    </Dialog.Portal>
  </Dialog.Root>;
}

/** The icon bar's warning mark and the status bar's "N plans near their limit": the same plans and line as the meters. */
export function useUsageWarnings(state: PlaceProps['state']): number {
  const { cards } = usePlans(state);
  return warningPlans(cards).length;
}

/** The status bar's plan fact (t-3845, settings-regroup audit section 4): the plan nearest its limit, named, with its percentage and
 *  when that window resets, then "+N" for the other plans at 80 % or more; a click opens Usage with that plan chosen. */
export function statusPlan(plans: readonly Plan[]): { plan: Plan; bar?: QuotaBar; more: number } | undefined {
  const warn = warningPlans(plans).sort((a, b) => (b.tightest ?? 0) - (a.tightest ?? 0));
  const plan = warn[0];
  if (!plan) return undefined;
  const bar = plan.windows.find((w) => w.state === 'fresh' && w.percent === plan.tightest);
  return { plan, ...(bar ? { bar } : {}), more: warn.length - 1 };
}

/** The phone's More (t-4421, the frame `phoneMore`): the fullest plan at any percentage, leaving out one whose machines are all offline
 *  (as the status bar does); undefined while no plan has a fresh reading. */
export function fullestPlan(plans: readonly Plan[]): Plan | undefined {
  return plans.filter((p) => p.tightest !== undefined && !planOffline(p)).sort((a, b) => (b.tightest ?? 0) - (a.tightest ?? 0))[0];
}

/** That plan as More's fact: named as the status bar names it, with its percentage. */
export function usePlanFact(state: Pick<PlaceProps['state'], 'fleet' | 'machines'>): string | undefined {
  const { cards } = usePlans(state);
  const plan = fullestPlan(cards);
  return plan ? t('shell-status-plan-bare', { name: visible(planName(plan)), percent: plan.tightest ?? 0 }) : undefined;
}

function UsageStatus({ state, nav }: PlaceProps) {
  const { cards, now } = usePlans(state);
  const fact = statusPlan(cards);
  if (!fact) return null;
  const { plan, bar, more } = fact;
  const name = visible(planName(plan));
  const percent = plan.tightest ?? 0;
  const title = [
    bar ? t('shell-status-plan-title', { name, percent, window: windowLabel(bar.window), detail: resetsText(bar.resetsAtMs, now) }) : name,
    ...(more > 0 ? [t('shell-plan-warnings', { count: more + 1 })] : []),
  ].join(' ');
  return <button type="button" className="shell-status__warn" title={title} aria-description={title} onClick={() => nav.go('usage', planItem(plan))}>
    <span aria-hidden className="shell-dot shell-dot--needs" />
    <span className="truncate">{bar ? t('shell-status-plan', { name, percent, when: resetShortText(bar.resetsAtMs, now) }) : t('shell-status-plan-bare', { name, percent })}</span>
    {more > 0 && <span className="shell-status__more">{t('shell-status-plan-more', { count: more })}</span>}
  </button>;
}

function useUsage({ state }: { state: Pick<PlaceProps['state'], 'fleet' | 'machines' | 'now'> }) {
  const { plans, cards, view, now } = usePlans(state);
  const v = useMemo(() => usageView(state.fleet, state.now), [state.fleet, state.now]);
  const projects = useMemo(() => projectsOf(v), [v]);
  return { plans, cards, projects, v, now, unknown: view.unknown };
}

/** "Not seen since 9:10", or "Not seen yet" for machines never heard from. */
/** The item a plan opens with. A folded card opens as its first machine's own plan, which the breadcrumb can name and which is still a card when the fold ends. */
export const planItem = (p: Plan) => (p.folded?.[0] ? `plan:machine:${p.tool}:${p.folded[0].machine.id}` : `plan:${p.key}`);
/** Whether `item` (a plan the window chose, say from the status bar) is this card: a folded card also holds each of its machines' own plans. */
export const planChosen = (p: Plan, item: string | undefined) => !!item && (item === planItem(p) || (p.folded?.some((f) => item === `plan:machine:${p.tool}:${f.machine.id}`) ?? false));
/** t-3845: a plan's name from its key alone (`group:<tool>:<group>`, `machine:<tool>:<machine id>`), as `planName` gives it, for the
 *  breadcrumb, which has no quota readings. */
export function planLabel(state: Pick<PlaceProps['state'], 'machines'>, key: string): string | undefined {
  const [kind, tool, ...rest] = key.split(':');
  const what = rest.join(':');
  if (!tool || !what) return undefined;
  if (kind === 'group') return what;
  if (kind === 'machine') return state.machines.find((m) => m.id === what)?.name ?? tool;
  return undefined;
}
export const projectItem = (p: Pick<UsageProject, 'key'>) => `project:${p.key}`;

function Percent({ value, warn, exhausted }: { value: number; warn: boolean; exhausted?: boolean }) {
  return <span className={`shell-usage__pct${exhausted ? ' shell-usage__pct--exhausted' : warn ? ' shell-usage__pct--warn' : ''}`}>{t('usage-machine-percent', { percent: value })}</span>;
}

function Meter({ value, label }: { value: number; label: string }) {
  return <span role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={value} aria-label={label} className="shell-usage__meter">
    <span className={value >= WARN_PERCENT ? 'shell-usage__fill shell-usage__fill--warn' : 'shell-usage__fill'} style={{ width: `${value === 0 ? 0 : Math.max(value, 2)}%` }} />
  </span>;
}

function UsageSecond(props: PlaceProps) {
  const { nav } = props;
  const { cards, projects } = useUsage(props);
  const [filter, setFilter] = useState('');
  const warn = warningPlans(cards).length;
  const guest = useContext(GuestContext);
  const shownPlans = cards.filter((p) => matches(filter, planName(p), toolName(p.tool), ...p.machines.map((m) => m.name)));
  const shownProjects = projects.filter((p) => matches(filter, p.name));
  return <>
    <SideHead labelKey="ide-tab-usage" />
    <FilterField value={filter} onChange={setFilter} label={t('shell-usage-filter')} className="shell-usage__filter shell-side-filter" />
    <div className="shell-list">
      <ListRow current={!nav.item} onClick={() => nav.go('usage')} leading={<Tile icon="gauge" colour="violet" />}
        label={<span className="shell-two"><b>{t('shell-usage-all')}</b>{!(guest && cards.length === 0) && <span>{t('shell-usage-all-line', { count: cards.length, warn })}</span>}</span>} />
      {shownPlans.length > 0 && <div className="shell-group"><span>{t('shell-usage-plans')}</span></div>}
      {shownPlans.map((p) => <ListRow key={p.key} current={planChosen(p, nav.item)} onClick={() => nav.go('usage', planItem(p))} leading={<Tile icon="gauge" colour="violet" />}
        label={<span className="shell-two"><b dir="auto">{visible(planName(p))}</b><span>{toolName(p.tool)} · {p.machines.map((m) => visible(m.name)).join(', ')}</span></span>}
        meta={planOffline(p) || p.tightest === undefined ? <span className="shell-meta">—</span> : <Percent value={p.tightest} warn={planWarns(p)} exhausted={p.tightest === 100} />} />)}
      {shownProjects.length > 0 && <div className="shell-group"><span>{t('shell-usage-projects')}</span></div>}
      {shownProjects.map((p) => <ListRow key={p.key} current={nav.item === projectItem(p)} onClick={() => nav.go('usage', projectItem(p))} leading={<Tile icon="folder" colour="teal" />}
        label={<span className="shell-two"><b dir="auto">{visible(p.name)}</b><span>{p.tokens > 0
          ? t('shell-usage-project-line', { count: p.agents.length, total: p.tokens, tokens: shortCount(p.tokens) })
          : t('shell-usage-project-line-none', { count: p.agents.length })}</span></span>} />)}
    </div>
  </>;
}

// Where All plans is drawn: the Usage place's main area (`page`), the phone's Usage screen (`phone`, t-10263 S6) or the right sidebar's
// Usage tab (`side`, t-10475). The phone and the sidebar have their own title (the top bar, the tab) and their own scroll and margins.
type AllPlansAt = 'page' | 'phone' | 'side' | 'tab';
function UsageSummary({ cards, projects, now }: Pick<ReturnType<typeof useUsage>, 'cards' | 'projects' | 'now'>) {
  const plan = fullestPlan(cards);
  const bar = plan?.windows.find((w) => w.state === 'fresh' && w.percent === plan.tightest);
  // Project agents already run from most to fewest tokens. Compare the leaders across all projects.
  let leader: UsageProject | undefined;
  for (const project of projects) {
    if ((project.agents[0]?.tokens ?? 0) > (leader?.agents[0]?.tokens ?? 0)) leader = project;
  }
  const agent = leader?.agents[0];
  if (!bar && !agent) return null;
  return <div className="shell-usage__summary">
    {plan && bar && bar.percent !== undefined && <section className="shell-usage__fact" data-usage-limit={bar.percent === 100 ? 'exhausted' : bar.level}>
      <div className="shell-usage__ring" style={{ backgroundImage: `conic-gradient(currentColor ${bar.percent}%, var(--surface-2) 0)` }}>
        <strong>{t('quota-percent', { percent: bar.percent })}</strong>
      </div>
      <div className="min-w-0">
        <h3>{t('shell-usage-closest')}</h3>
        <strong><bdi>{visible(planName(plan))}</bdi> · {toolName(plan.tool)}</strong>
        <div className="shell-meta">{windowLabel(bar.window)} · {bar.resetsAtMs > now
          ? <span title={resetsText(bar.resetsAtMs, now)}>{t('quota-resets-at', { when: resetShortText(bar.resetsAtMs, now) })}</span>
          : t('quota-reset-unknown')}</div>
      </div>
    </section>}
    {leader && agent && <section className="shell-usage__fact" data-usage-leader="">
      <AgentAvatar agentId={agent.id} accent={agent.accent} kind={agent.kind} size="l" />
      <div className="min-w-0">
        <h3>{t('shell-usage-most')}</h3>
        <strong><bdi>{visible(agent.name)}</bdi> · <span title={String(agent.tokens)}>{shortCount(agent.tokens)}</span></strong>
        <div className="shell-meta"><bdi>{visible(leader.name)}</bdi> · {t('shell-usage-since')}</div>
      </div>
    </section>}
  </div>;
}

function AllPlans({ cards, unknown, projects, v, now, chosen, at = 'page' }: ReturnType<typeof useUsage> & { chosen?: string; at?: AllPlansAt }) {
  const most = Math.max(1, ...projects.map((p) => p.tokens));
  const fullest = fullestContext(v);
  const guest = useContext(GuestContext);
  const focus = useScrollFocus<HTMLDivElement>(at === 'page');
  return <div {...focus} role={focus.tabIndex === 0 ? 'region' : undefined}
    aria-label={focus.tabIndex === 0 ? t('shell-usage-all') : undefined}
    className={`shell-usage${at === 'page' ? ' shell-scroll' : ` shell-usage--${at}`}`} data-usage-all={at}>
    <header className="shell-usage__head">{at === 'page' && <h2 className="shell-main__title">{t('shell-usage-all')}</h2>}<span className="shell-meta">{t('shell-usage-reported')}</span></header>
    {(at === 'page' || at === 'phone') && (cards.length > 0 || (!guest && unknown.length > 0)) &&
      <ResetTimeline cards={cards} unknown={unknown} now={now} />}
    <UsageSummary cards={cards} projects={projects} now={now} />
    {cards.length === 0 ? <EmptyState icon="gauge" title={t(guest ? 'usage-limits-title' : 'shell-usage-no-plans')} line={t(guest ? 'quota-guest' : 'usage-limits-empty')} /> : (
      // Under a group head as Home's state groups are: the name and how many (ADR-0024 Amendment B S5).
      <section className="fleet-home-group" aria-label={t('shell-usage-plans')}>
        <h3 className={`fleet-home-group__title${at === 'page' ? ' sr-only' : ''}`}>{t('shell-usage-plans')}<span className="fleet-home-group__count">{cards.length}</span></h3>
        <div className="shell-usage__plans">
          {cards.map((p) => <QuotaPlanCard key={p.key} plan={p} now={now} current={planChosen(p, chosen)} showAgents shortReset />)}
        </div>
      </section>
    )}
    <div className="shell-usage__two">
      <section className="shell-usage__card" aria-label={t('shell-usage-tokens')}>
        <header className="shell-usage__cardhead"><h3><Icon name="folder" className="size-4" />{t('shell-usage-tokens')}</h3><span className="shell-meta">{t('shell-usage-since')}</span></header>
        {/* t-5503: only the projects that used tokens; none yet says so instead of a 0 beside an empty bar. */}
        {projects.length === 0 ? <p className="shell-meta">{t('empty-usage-hint')}</p>
          : !projects.some((p) => p.tokens > 0) ? <p className="shell-meta">{t('shell-usage-tokens-none')}</p>
          : <ul className="shell-usage__bars">{projects.filter((p) => p.tokens > 0).map((p) => <li key={p.key}>
          <bdi className="truncate" title={visible(p.name)}>{visible(p.name)}</bdi>
          <span className="shell-usage__track">{p.agents.filter((a) => a.tokens > 0).map((a) => <span key={a.id} title={`${visible(a.name)} · ${shortCount(a.tokens)}`} style={{ width: `${(a.tokens / most) * 100}%` }} />)}</span>
          <span className="shell-usage__num">{shortCount(p.tokens)}</span>
          <span className="shell-usage__num shell-meta">{p.activeMs > 0 ? duration(p.activeMs) : '—'}</span>
        </li>)}</ul>}
      </section>
      <section className="shell-usage__card" aria-label={t('shell-usage-context')}>
        <header className="shell-usage__cardhead"><h3><Icon name="agents" className="size-4" />{t('shell-usage-context')}</h3></header>
        {fullest.length === 0 ? <p className="shell-meta">{t('shell-usage-context-none')}</p> : <ul className="shell-usage__ctx">{fullest.map((a) => <li key={a.id}>
          <AgentAvatar agentId={a.id} accent={a.accent} kind={a.kind} size="s" /><bdi className="truncate" title={visible(a.name)}>{visible(a.name)}</bdi>
          <Meter value={a.contextPct ?? 0} label={t('usage-context', { percent: a.contextPct ?? 0 })} /><Percent value={a.contextPct ?? 0} warn={(a.contextPct ?? 0) >= WARN_PERCENT} />
        </li>)}</ul>}
      </section>
    </div>
    {/* ADR-0149: each machine's default login, where Usage is drawn (the window's page, the phone and the sidebar alike). */}
    <DefaultLoginsSection />
  </div>;
}

/** The project's plan limits as the hub answers them (what its agents see); undefined while it is read, null where it cannot be. */
function useProjectView(projectId: string | undefined): ProjectQuotaView | null | undefined {
  const access = useQuotaViewAccess();
  const [view, setView] = useState<ProjectQuotaView | null | undefined>(undefined);
  useEffect(() => {
    if (!access || !projectId) { setView(null); return undefined; }
    let live = true;
    setView(undefined);
    access.view(projectId).then((v) => { if (live) setView(v); }, () => { if (live) setView(null); });
    return () => { live = false; };
  }, [access, projectId]);
  return view;
}

function ProjectUsage({ project, projectId, plans }: { project: UsageProject; projectId?: string; plans: readonly Plan[] }) {
  const view = useProjectView(projectId);
  const allowed = view?.allowed ?? [];
  const focus = useScrollFocus<HTMLDivElement>();
  return <div {...focus} role={focus.tabIndex === 0 ? 'region' : undefined}
    aria-label={focus.tabIndex === 0 ? visible(project.name) : undefined} className="shell-scroll shell-usage">
    <header className="shell-usage__head"><h2 className="shell-main__title">{visible(project.name)}</h2>
      {/* F519061: no tokens reported yet is said so, as the project's row says it, never "0 tokens". */}
      <span className="shell-meta">{project.tokens > 0
        ? <>{t('usage-agents', { count: project.agents.length })} · {t('shell-usage-project-tokens', { total: project.tokens, tokens: shortCount(project.tokens) })}</>
        : t('shell-usage-project-line-none', { count: project.agents.length })}</span></header>
    <section className="shell-usage__card" aria-label={t('shell-usage-may-use')}>
      <header className="shell-usage__cardhead"><h3>{t('shell-usage-may-use')}</h3><span className="shell-meta">{t('shell-usage-may-use-line')}</span></header>
      {view === undefined ? <p className="shell-meta">{t('quota-view-loading')}</p>
        : <PlanChips key={projectId ?? project.key} projectId={projectId} plans={plans} allowed={view?.allowed ?? []} />}
    </section>
    {view && allowed.length > 0 && <div className="shell-usage__plans">{allowed.map((r) => {
      const states = view.routes.filter((s) => s.route === r.route && s.kind === r.kind);
      return <section key={`${r.route}\u0000${r.kind}`} className="shell-usage__card" aria-label={r.route}>
        <header className="shell-usage__cardhead"><h3>{visible(r.route)}</h3><Tag>{toolName(r.kind)}</Tag></header>
        {states.length === 0 ? <p className="shell-meta">{t('shell-usage-no-report')}</p> : states.map((s) => <div key={`${s.machine}\u0000${s.window}`} className="shell-usage__route">
          <span className="shell-meta">{windowLabel(s.window)}</span><Pill tone={routeTone(s)}>{t(routeStateKey(s))}</Pill>
          {(s.state === 'fresh' || s.state === 'exhausted') && s.resetsAt > view.now && <span className="shell-meta">{resetsText(s.resetsAt, view.now)}</span>}
        </div>)}
      </section>;
    })}</div>}
    <section className="shell-usage__card" aria-label={t('shell-usage-its-agents')}>
      <header className="shell-usage__cardhead"><h3><Icon name="agents" className="size-4" />{t('shell-usage-its-agents')}</h3></header>
      <ul className="shell-usage__ctx">{project.agents.map((a) => <li key={a.id}>
        <AgentAvatar agentId={a.id} accent={a.accent} kind={a.kind} size="s" /><bdi className="truncate" title={visible(a.name)}>{visible(a.name)}</bdi>
        <span className="shell-usage__num shell-meta">{a.tokens > 0 ? shortCount(a.tokens) : '—'}</span>
        {a.contextPct !== undefined ? <><Meter value={a.contextPct} label={t('usage-context', { percent: a.contextPct })} /><Percent value={a.contextPct} warn={a.contextPct >= WARN_PERCENT} /></> : <span />}
      </li>)}</ul>
    </section>
  </div>;
}

function UsageMain(props: PlaceProps) {
  const u = useUsage(props);
  const item = props.nav.item;
  if (item?.startsWith('project:')) {
    const project = u.projects.find((p) => projectItem(p) === item);
    if (project) {
      const projectId = props.state.fleet.find((a) => (a.project || a.workspace) === project.name && a.projectId)?.projectId;
      return <ProjectUsage project={project} projectId={projectId} plans={u.plans} />;
    }
  }
  return <AllPlans {...u} chosen={item} />;
}

/** The phone's Usage screen (t-10263 S6, ADR-0024 Amendment B): the window's All plans page, its plans as cards under a Plans head,
 *  then tokens by project and the fullest contexts, in place of the old side panel's Usage (machines, stat tiles, per-machine rows):
 *  a machine's CPU, memory and disk are Machines', reached from More as in the window. */
export function PhoneUsage({ fleet, machines }: { fleet: PlaceProps['state']['fleet']; machines: PlaceProps['state']['machines'] }) {
  return <UsageAt at="phone" fleet={fleet} machines={machines} />;
}

/** The right sidebar's Usage tab (t-10475): the same All plans page in one column, under the tab's own name, in place of the old panel
 *  (machines' gauges, stat tiles, per-machine rows); the machines' figures are Machines' and the icon bar's machine health. */
export function SideUsage({ fleet, machines }: { fleet: PlaceProps['state']['fleet']; machines: PlaceProps['state']['machines'] }) {
  return <UsageAt at="side" fleet={fleet} machines={machines} />;
}

/** Machines' Plans tab (ADR-0024 Amendment C, S3): All plans under the place's own head and tabs. */
export function MachinesPlans({ fleet, machines }: { fleet: PlaceProps['state']['fleet']; machines: PlaceProps['state']['machines'] }) {
  return <UsageAt at="tab" fleet={fleet} machines={machines} />;
}

function UsageAt({ at, fleet, machines }: { at: AllPlansAt; fleet: PlaceProps['state']['fleet']; machines: PlaceProps['state']['machines'] }) {
  const { now } = useQuota();
  const u = useUsage({ state: { fleet, machines, now } });
  return <AllPlans {...u} at={at} />;
}

export const usagePlace: Place = {
  id: 'usage',
  icon: 'gauge',
  labelKey: 'ide-tab-usage',
  tone: 'warn',
  useCount: useUsageWarnings,
  Status: UsageStatus,
  itemLabel: (state, item) => (item.startsWith('project:') ? visible(item.slice('project:'.length)) : item.startsWith('plan:') ? planLabel(state, item.slice('plan:'.length)) : undefined),
  Second: UsageSecond,
  Main: UsageMain,
};
