// Usage (t-3703, agent-199's part of the shell; agent-197's frames `usage` and `usageProject`): the plans and the projects in the second
// area; All plans, or the chosen project, in the main area. Plan limits are only what the tools reported (ADR-0091); tokens are since
// each agent started; no money. The word is "plan", never "route".
import { SideHead } from '../../sideHead';
import { useEffect, useMemo, useState } from 'react';
import { t } from '../../../i18n';
import { Icon } from '../../../components/Icon';
import { AgentAvatar, EmptyState, ListRow, Pill, Tag } from '../../../components/kit';
import { useQuota } from '../../../components/Quota';
import { shortCount } from '../../../components/sessionChoice';
import { visible } from '../../../net/hidden';
import { quotaView, resetShortText, resetsText, toolName, windowLabel, WARN_PERCENT, type QuotaBar } from '../../../net/quota';
import { routeStateKey, routeTone, useQuotaViewAccess, type GroupWord, type ProjectQuotaView, type QuotaViewAccess } from '../../../net/quotaView';
import { ago, duration } from '../../../net/time';
import { agentKindOf } from '../../../net/fleet';
import { usageView } from '../../../net/usageView';
import type { Place, PlaceProps } from '../../place';
import { fullestContext, matches, planName, planOffline, plansOf, planWarns, projectsOf, warningPlans, type Plan, type UsageProject } from './plans';
import { PlanChips } from './PlanChips';
import './usage.css';

// The second and the main area both need the group words: one read serves both, and a visit a minute later reads them again.
const WORDS_FOR_MS = 60_000;
let wordsRead: { access: QuotaViewAccess; at: number; words: Promise<GroupWord[]> } | undefined;
function readWords(access: QuotaViewAccess, groups: () => Promise<GroupWord[]>): Promise<GroupWord[]> {
  const now = Date.now();
  if (!wordsRead || wordsRead.access !== access || now - wordsRead.at > WORDS_FOR_MS) wordsRead = { access, at: now, words: groups().catch(() => []) };
  return wordsRead.words;
}

/** The owner's group words, read once while Usage shows (only the owner of the whole hub has them); none otherwise. */
function useGroupWords(): readonly GroupWord[] {
  const access = useQuotaViewAccess();
  const [words, setWords] = useState<readonly GroupWord[]>([]);
  useEffect(() => {
    const groups = access?.groups;
    if (!access || !groups) { setWords([]); return undefined; }
    let live = true;
    void readWords(access, () => groups.call(access)).then((w) => { if (live) setWords(w); });
    return () => { live = false; };
  }, [access]);
  return words;
}

function usePlans(state: Pick<PlaceProps['state'], 'fleet' | 'machines'>) {
  const { obs, machines: names, now } = useQuota();
  const words = useGroupWords();
  const plans = useMemo(() => plansOf(quotaView(obs, state.fleet, names, now), words, state.fleet, state.machines), [obs, names, now, words, state.fleet, state.machines]);
  return { plans, now };
}

/** The icon bar's warning mark and the status bar's "N plans near their limit": the same plans and line as the meters. */
export function useUsageWarnings(state: PlaceProps['state']): number {
  const { plans } = usePlans(state);
  return warningPlans(plans).length;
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
  const { plans } = usePlans(state);
  const plan = fullestPlan(plans);
  return plan ? t('shell-status-plan-bare', { name: visible(planName(plan)), percent: plan.tightest ?? 0 }) : undefined;
}

function UsageStatus({ state, nav }: PlaceProps) {
  const { plans, now } = usePlans(state);
  const fact = statusPlan(plans);
  if (!fact) return null;
  const { plan, bar, more } = fact;
  const name = visible(planName(plan));
  const percent = plan.tightest ?? 0;
  const title = [
    bar ? t('shell-status-plan-title', { name, percent, window: windowLabel(bar.window), detail: resetsText(bar.resetsAtMs, now) }) : name,
    ...(more > 0 ? [t('shell-plan-warnings', { count: more + 1 })] : []),
  ].join(' ');
  return <button type="button" className="shell-status__warn" title={title} aria-label={title} onClick={() => nav.go('usage', planItem(plan))}>
    <Icon name="warn" className="size-3.5" />
    <span className="truncate">{bar ? t('shell-status-plan', { name, percent, when: resetShortText(bar.resetsAtMs, now) }) : t('shell-status-plan-bare', { name, percent })}</span>
    {more > 0 && <span className="shell-status__more">{t('shell-status-plan-more', { count: more })}</span>}
  </button>;
}

function useUsage({ state }: Pick<PlaceProps, 'state'>) {
  const { plans, now } = usePlans(state);
  const v = useMemo(() => usageView(state.fleet, state.now), [state.fleet, state.now]);
  const projects = useMemo(() => projectsOf(v), [v]);
  return { plans, projects, v, now };
}

/** "Not seen since 9:10", or "Not seen yet" for machines never heard from. */
const notSeen = (p: Plan, now: number): string => {
  const last = Math.max(0, ...p.machines.map((m) => m.lastSeenMs));
  return last > 0 ? t('shell-usage-not-seen', { when: ago(last, now) }) : t('shell-usage-not-seen-yet');
};

export const planItem = (p: Plan) => `plan:${p.key}`;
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

function Percent({ value, warn }: { value: number; warn: boolean }) {
  return <span className={`shell-usage__pct${warn ? ' shell-usage__pct--warn' : ''}`}>{t('usage-machine-percent', { percent: value })}</span>;
}

function Meter({ value, label }: { value: number; label: string }) {
  return <span role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={value} aria-label={label} className="shell-usage__meter">
    <span className={value >= WARN_PERCENT ? 'shell-usage__fill shell-usage__fill--warn' : 'shell-usage__fill'} style={{ width: `${value === 0 ? 0 : Math.max(value, 2)}%` }} />
  </span>;
}

function UsageSecond(props: PlaceProps) {
  const { nav } = props;
  const { plans, projects } = useUsage(props);
  const [filter, setFilter] = useState('');
  const warn = warningPlans(plans).length;
  const shownPlans = plans.filter((p) => matches(filter, planName(p), toolName(p.tool)));
  const shownProjects = projects.filter((p) => matches(filter, p.name));
  return <>
    <SideHead labelKey="ide-tab-usage" />
    <label className="shell-usage__filter"><Icon name="search" className="size-3.5 text-muted" />
      <input type="search" value={filter} onChange={(e) => setFilter(e.target.value)} placeholder={t('shell-usage-filter')} aria-label={t('shell-usage-filter')} />
    </label>
    <div className="shell-list">
      <ListRow current={!nav.item} onClick={() => nav.go('usage')} leading={<Icon name="gauge" className="size-4 text-muted" />}
        label={<span className="shell-two"><b>{t('shell-usage-all')}</b><span>{t('shell-usage-all-line', { count: plans.length, warn })}</span></span>} />
      {shownPlans.length > 0 && <div className="shell-group"><span>{t('shell-usage-plans')}</span></div>}
      {shownPlans.map((p) => <ListRow key={p.key} current={nav.item === planItem(p)} onClick={() => nav.go('usage', planItem(p))} leading={<Icon name="gauge" className="size-4 text-muted" />}
        label={<span className="shell-two"><b>{visible(planName(p))}</b><span>{toolName(p.tool)} · {p.machines.map((m) => visible(m.name)).join(', ')}</span></span>}
        meta={planOffline(p) || p.tightest === undefined ? <span className="shell-meta">—</span> : <Percent value={p.tightest} warn={planWarns(p)} />} />)}
      {shownProjects.length > 0 && <div className="shell-group"><span>{t('shell-usage-projects')}</span></div>}
      {shownProjects.map((p) => <ListRow key={p.key} current={nav.item === projectItem(p)} onClick={() => nav.go('usage', projectItem(p))} leading={<Icon name="folder" className="size-4 text-muted" />}
        label={<span className="shell-two"><b>{visible(p.name)}</b><span>{t('usage-agents', { count: p.agents.length })} · {shortCount(p.tokens)}</span></span>} />)}
    </div>
  </>;
}

function WindowCell({ b, now }: { b: QuotaBar | undefined; now: number }) {
  if (!b) return <span className="shell-meta">—</span>;
  if (b.state === 'reset' || b.percent === undefined) return <span className="shell-meta">{t('quota-reset')}</span>;
  const label = `${windowLabel(b.window)}: ${t('quota-percent', { percent: b.percent })}`;
  return <span className="shell-usage__cell">
    <span className="shell-usage__cellrow"><Meter value={b.percent} label={label} /><Percent value={b.percent} warn={b.percent >= WARN_PERCENT} /></span>
    {/* t-4422: the reset short (its day and time) beside the sidebar, the long form in its tooltip. */}
    {b.state === 'stale' ? <span className="shell-meta">{t('quota-stale')}</span>
      : b.resetsAtMs > now ? <span className="shell-meta" title={resetsText(b.resetsAtMs, now)}>{t('quota-resets-at', { when: resetShortText(b.resetsAtMs, now) })}</span>
        : <span className="shell-meta">{t('quota-reset-unknown')}</span>}
  </span>;
}

function AllPlans({ plans, projects, v, now, chosen }: ReturnType<typeof useUsage> & { chosen?: string }) {
  const windows = [...new Set(plans.flatMap((p) => p.windows.map((b) => b.window)))];
  const most = Math.max(1, ...projects.map((p) => p.tokens));
  const fullest = fullestContext(v);
  return <div className="shell-scroll shell-usage">
    <header className="shell-usage__head"><h2 className="shell-main__title">{t('shell-usage-all')}</h2><span className="shell-meta">{t('shell-usage-reported')}</span></header>
    {plans.length === 0 ? <EmptyState icon="gauge" title={t('shell-usage-no-plans')} line={t('usage-limits-empty')} /> : (
      <div className="shell-usage__card shell-usage__table-card">
        <table className="shell-usage__table">
          <thead><tr><th>{t('shell-usage-plan')}</th>{windows.map((w) => <th key={w}>{windowLabel(w)}</th>)}<th>{t('shell-usage-agents-on')}</th><th>{t('shell-usage-signed-in-on')}</th></tr></thead>
          <tbody>{plans.map((p) => <tr key={p.key} aria-current={chosen === planItem(p) ? 'true' : undefined}>
            <td><b>{visible(planName(p))}</b> <Tag>{toolName(p.tool)}</Tag></td>
            {planOffline(p) ? <td colSpan={Math.max(1, windows.length)}><span className="shell-meta">{notSeen(p, now)}</span></td>
              : windows.map((w) => <td key={w}><WindowCell b={p.windows.find((b) => b.window === w)} now={now} /></td>)}
            <td>{p.agents.length === 0 ? <span className="shell-meta">{t('shell-usage-none')}</span>
              : <span className="shell-usage__avatars">{p.agents.slice(0, 4).map((a) => <AgentAvatar key={a.id} accent={a.accent} kind={agentKindOf(a)} size="s" label={a.name} />)}<span className="shell-meta">{p.agents.length}</span></span>}</td>
            <td className="shell-meta">{p.machines.map((m, i) => <span key={m.id}>{i > 0 && ', '}<span className="shell-usage__machine">{visible(m.name)}</span></span>)}</td>
          </tr>)}</tbody>
        </table>
      </div>
    )}
    <div className="shell-usage__two">
      <section className="shell-usage__card" aria-label={t('shell-usage-tokens')}>
        <header className="shell-usage__cardhead"><h3><Icon name="folder" className="size-4" />{t('shell-usage-tokens')}</h3><span className="shell-meta">{t('shell-usage-since')}</span></header>
        {projects.length === 0 ? <p className="shell-meta">{t('empty-usage-hint')}</p> : <ul className="shell-usage__bars">{projects.map((p) => <li key={p.key}>
          <span className="truncate">{visible(p.name)}</span>
          <span className="shell-usage__track">{p.agents.filter((a) => a.tokens > 0).map((a) => <span key={a.id} title={`${a.name} · ${shortCount(a.tokens)}`} style={{ width: `${(a.tokens / most) * 100}%`, background: a.accent }} />)}</span>
          <span className="shell-usage__num">{shortCount(p.tokens)}</span>
          <span className="shell-usage__num shell-meta">{p.activeMs > 0 ? duration(p.activeMs) : '—'}</span>
        </li>)}</ul>}
      </section>
      <section className="shell-usage__card" aria-label={t('shell-usage-context')}>
        <header className="shell-usage__cardhead"><h3><Icon name="agents" className="size-4" />{t('shell-usage-context')}</h3></header>
        {fullest.length === 0 ? <p className="shell-meta">{t('shell-usage-context-none')}</p> : <ul className="shell-usage__ctx">{fullest.map((a) => <li key={a.id}>
          <AgentAvatar accent={a.accent} kind={a.kind} size="s" /><span className="truncate">{visible(a.name)}</span>
          <Meter value={a.contextPct ?? 0} label={t('usage-context', { percent: a.contextPct ?? 0 })} /><Percent value={a.contextPct ?? 0} warn={(a.contextPct ?? 0) >= WARN_PERCENT} />
        </li>)}</ul>}
      </section>
    </div>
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
  return <div className="shell-scroll shell-usage">
    <header className="shell-usage__head"><h2 className="shell-main__title">{visible(project.name)}</h2>
      <span className="shell-meta">{t('usage-agents', { count: project.agents.length })} · {t('shell-usage-project-tokens', { tokens: shortCount(project.tokens) })}</span></header>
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
        <AgentAvatar accent={a.accent} kind={a.kind} size="s" /><span className="truncate">{visible(a.name)}</span>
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
