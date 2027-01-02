import { readFileSync } from 'node:fs';
import { beforeEach, describe, expect, it } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import { setLanguage, t } from '../../../i18n';
import type { AgentTileModel } from '../../../model';
import { quotaView, resetShortText, resetsText, type QuotaObs } from '../../../net/quota';
import { usageView } from '../../../net/usageView';
import type { MachineModel } from '../../../net/view';
import type { PanelState } from '../../../layout/panels';
import type { HostActions } from '../../../layout/builtinPanels';
import type { PlaceProps } from '../../place';
import { GuestContext, QuotaProvider } from '../../../components/Quota';
import { fullestContext, matches, planName, planOffline, plansOf, planWarns, projectsOf, warningPlans } from './plans';
import { usagePlace } from './index';
import { chipRoutes, routeOf, toggled } from './PlanChips';

beforeEach(() => setLanguage('en'));

const NOW = Date.UTC(2026, 11, 7, 12, 0);
const machines: MachineModel[] = [
  { id: 'laptop', name: 'laptop', os: 'linux', online: true, agentsRunning: 2, lastSeenMs: NOW },
  { id: 'mac', name: 'studio-mac', os: 'macos', online: true, agentsRunning: 1, lastSeenMs: NOW },
  { id: 'win', name: 'win-desk', os: 'windows', online: false, agentsRunning: 0, lastSeenMs: NOW - 3 * 3_600_000 },
];
const agent = (id: string, kind: string, machineId: string, project: string, tokens: number): AgentTileModel => ({
  id, name: `${kind} · ${id}`, accent: 'var(--agent-teal)', machine: machineId, machineId, workspace: project, project, projectId: `p-${project}`,
  state: 'working', preview: '', kind, tokens,
} as AgentTileModel);
const fleet = [agent('amber', 'claude-code', 'laptop', 'shop-api', 1_600_000), agent('sky', 'claude-code', 'mac', 'shop-api', 1_400_000), agent('teal', 'codex', 'laptop', 'web-app', 900_000)];
const obs: QuotaObs[] = [
  { machineId: 'laptop', tool: 'claude-code', window: 'five_hour', usedPercent: 84, resetsAtMs: NOW + 3_600_000, observedAtMs: NOW - 60_000 },
  { machineId: 'mac', tool: 'claude-code', window: 'five_hour', usedPercent: 70, resetsAtMs: NOW + 3_600_000, observedAtMs: NOW - 30_000 },
  { machineId: 'laptop', tool: 'claude-code', window: 'seven_day', usedPercent: 40, resetsAtMs: NOW + 86_400_000, observedAtMs: NOW - 60_000 },
  { machineId: 'laptop', tool: 'codex', window: 'five_hour', usedPercent: 12, resetsAtMs: NOW + 3_600_000, observedAtMs: NOW - 60_000 },
  { machineId: 'win', tool: 'codex', window: 'five_hour', usedPercent: 50, resetsAtMs: NOW + 3_600_000, observedAtMs: NOW - 120_000 },
];
const names = new Map(machines.map((m) => [m.id, m.name]));
const view = () => quotaView(obs, fleet, names, NOW);
const words = [{ machine: 'laptop', kind: 'claude-code', account: 'a', group: 'team-max' }, { machine: 'mac', kind: 'claude-code', account: 'a', group: 'team-max' }];

describe('Usage plans', () => {
  it('make one plan of a group across machines, its freshest reading per window', () => {
    const plans = plansOf(view(), words, fleet, machines);
    const team = plans.find((p) => p.group === 'team-max');
    expect(team?.machines.map((m) => m.name)).toEqual(['laptop', 'studio-mac']);
    expect(team?.windows.map((b) => [b.window, b.percent])).toEqual([['five_hour', 70], ['seven_day', 40]]);
    expect(team?.tightest).toBe(70);
    expect(team?.agents.map((a) => a.id)).toEqual(['amber', 'sky']);
  });

  it('leaves machine-wide readings on their machine when several named groups could apply', () => {
    const ambiguous = [...words, { machine: 'laptop', kind: 'claude-code', account: 'b', group: 'personal' }];
    const plans = plansOf(view(), ambiguous, fleet, machines);
    expect(plans.find((p) => p.group === 'team-max')?.machines.map((m) => m.id)).toEqual(['mac']);
    expect(plans.find((p) => p.key === 'machine:claude-code:laptop')?.windows[0]?.percent).toBe(84);
    expect(plans.some((p) => p.group === 'personal')).toBe(false);
  });

  it('name an ungrouped plan by its machine, and warn from 80 %', () => {
    const plans = plansOf(view(), [], fleet, machines);
    expect(plans.map(planName)).toEqual(['laptop', 'laptop', 'studio-mac', 'win-desk']);
    expect(plans.filter(planWarns).map((p) => p.tool)).toEqual(['claude-code']);
  });

  it('warn of the plans past the line with a machine online, the same plans the meters draw', () => {
    expect(warningPlans(plansOf(view(), [], fleet, machines)).map(planName)).toEqual(['laptop']);
    expect(warningPlans(plansOf(view(), words, fleet, machines))).toEqual([]);
    const away = machines.map((m) => (m.id === 'laptop' ? { ...m, online: false } : m));
    expect(warningPlans(plansOf(view(), [], fleet, away))).toEqual([]);
  });

  it('give the icon bar and the status bar that count from the quota the window has', () => {
    const Count = ({ state }: { state: PanelState }) => <b>{usagePlace.useCount?.(state)}</b>;
    const st = { fleet, machines, approvals: [], attention: [], changed: [], messages: [], boards: [], projects: [], now: NOW, link: 'live' } as PanelState;
    expect(usagePlace.tone).toBe('warn');
    expect(renderToStaticMarkup(<QuotaProvider obs={obs} machines={names} fixedNow={NOW}><Count state={st} /></QuotaProvider>)).toBe('<b>1</b>');
    expect(renderToStaticMarkup(<QuotaProvider obs={[]} machines={names} fixedNow={NOW}><Count state={st} /></QuotaProvider>)).toBe('<b>0</b>');
  });

  it('show a plan whose machines are all offline as not seen', () => {
    const win = plansOf(view(), [], fleet, machines).find((p) => p.machines[0]?.id === 'win');
    expect(win && planOffline(win)).toBe(true);
  });

  it('sum a project across machines and list its agents by tokens', () => {
    const projects = projectsOf(usageView(fleet, NOW));
    expect(projects.map((p) => [p.name, p.tokens, p.agents.map((a) => a.name)])).toEqual([
      ['shop-api', 3_000_000, ['claude-code · amber', 'claude-code · sky']], ['web-app', 900_000, ['codex · teal']],
    ]);
    expect(fullestContext(usageView(fleet, NOW))).toEqual([]);
  });

  it('filter on what a row shows, ignoring case', () => {
    expect(matches('SHOP', 'shop-api')).toBe(true);
    expect(matches('', 'x')).toBe(true);
    expect(matches('mac', 'laptop', 'Claude Code')).toBe(false);
  });
});

const state: PanelState = { fleet, machines, approvals: [], attention: [], changed: [], messages: [], boards: [], projects: [], now: NOW, link: 'live' };
const props = (item?: string): PlaceProps => ({
  state, sources: {} as PlaceProps['sources'], actions: {} as HostActions,
  nav: { place: 'usage', item, go: () => {} }, host: { workspace: () => null, panel: () => null, agentList: () => null },
});
const draw = (el: React.ReactElement) => renderToStaticMarkup(<QuotaProvider obs={obs} machines={names} fixedNow={NOW}>{el}</QuotaProvider>);

describe('the Usage place', () => {
  it('names its strings in English and Turkish', () => {
    for (const lang of ['en', 'tr'] as const) {
      setLanguage(lang);
      for (const k of ['shell-usage-closest', 'shell-usage-most', 'shell-usage-all', 'shell-usage-plans', 'shell-usage-projects', 'shell-usage-may-use', 'shell-usage-tokens', 'shell-usage-context']) expect(t(k), `${lang} ${k}`).not.toBe(k);
      expect(t('shell-usage-all-line', { count: 4, warn: 1 })).toMatch(/4/);
    }
  });

  it('leads with an exhausted online plan and the reset time of its fullest window', () => {
    const readings = obs.map((o) => o.machineId === 'mac' ? { ...o, usedPercent: 100 } : o);
    const html = renderToStaticMarkup(<QuotaProvider obs={readings} machines={names} fixedNow={NOW}>
      <usagePlace.Main {...props()} />
    </QuotaProvider>);
    const fact = html.match(/data-usage-limit="exhausted"([\s\S]*?)<\/section>/)?.[1];
    expect(fact).toContain('studio-mac');
    expect(fact).toContain('100%');
    expect(fact).toContain(resetShortText(NOW + 3_600_000, NOW));
    expect(fact).not.toContain('laptop');
    expect(html).toContain('text-danger border-danger');
    expect(html).toContain('bg-danger');
    const Second = usagePlace.Second!;
    const side = renderToStaticMarkup(<QuotaProvider obs={readings} machines={names} fixedNow={NOW}>
      <Second {...props()} />
    </QuotaProvider>);
    expect(side).toContain('shell-usage__pct--exhausted');
    expect(side).toContain('shell-usage__pct--warn');
  });

  it('keeps stale and offline plans in the list and out of the summary', () => {
    const readings = obs.map((o) => ({ ...o, usedPercent: 100,
      observedAtMs: o.machineId === 'win' ? NOW : NOW - 10 * 86_400_000 }));
    const html = renderToStaticMarkup(<QuotaProvider obs={readings} machines={names} fixedNow={NOW}>
      <usagePlace.Main {...props()} />
    </QuotaProvider>);
    expect(html).not.toContain('data-usage-limit');
    expect(html).toContain('win-desk');
    expect(html).toContain('studio-mac');
  });

  it('finds the busiest agent even outside the largest project and shows the time basis', () => {
    const agents = fleet.map((a) => a.id === 'teal' ? { ...a, tokens: 2_000_000 } : a);
    const html = draw(<usagePlace.Main {...props()} state={{ ...state, fleet: agents }} />);
    const fact = html.match(/data-usage-leader=""([\s\S]*?)<\/section>/)?.[1];
    expect(fact).toContain('codex · teal');
    expect(fact).toContain('web-app');
    expect(fact).toContain('2M');
    expect(fact).toContain(t('shell-usage-since'));
  });

  // t-19506: a guest gets no plan limits, so All plans does not say "0 plans"; the row stays, as the way back to the whole page.
  it('says no plan count to a guest with none, and keeps it for the owner', () => {
    const Second = usagePlace.Second!;
    const none = (guest: boolean) => renderToStaticMarkup(<QuotaProvider obs={[]} machines={names} fixedNow={NOW}>
      <GuestContext.Provider value={guest}><Second {...props()} /></GuestContext.Provider></QuotaProvider>);
    expect(none(true)).toContain('All plans');
    expect(none(true)).not.toContain('0 plans');
    expect(none(false)).toContain('0 plans');
  });

  it('lists All plans, then the plans with their tightest window, then the projects', () => {
    const Second = usagePlace.Second!;
    const html = draw(<Second {...props()} />);
    expect(html).toContain('All plans');
    expect(html).toContain('4 plans · 1 above 80%');
    expect(html).toContain('84%');
    expect(html).toContain('shop-api');
    expect(html).not.toMatch(/route/i);
  });

  it('opens on All plans: a card per plan with its windows, then tokens by project', () => {
    const html = draw(<usagePlace.Main {...props()} />);
    expect(html.match(/data-quota-plan/g)).toHaveLength(4);
    expect(html).toContain('No reading yet');
    expect(html).toContain('Not seen since');
    expect(html).toContain('Tokens by project');
    expect(html).not.toMatch(/\$|USD|route/i);
  });

  it('keeps a window cell short beside the sidebar: the reset as its day and time, the long form in its tooltip (t-4422)', () => {
    const html = draw(<usagePlace.Main {...props()} />);
    const long = resetsText(NOW + 3_600_000, NOW);
    expect(long).toMatch(/^Resets in 1 h 0 min \(/);
    const cell = new RegExp(`<span title="${long.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}">Resets ([^<]+)</span>`);
    const short = html.match(cell)?.[1];
    expect(short).toBe(resetShortText(NOW + 3_600_000, NOW));
    expect(short).not.toMatch(/ in |\(|GMT|UTC/);
    // Each machine a sign-in is on stays on one line.
    expect(html).toContain('studio-mac</li>');
  });

  it('never breaks a percentage from its sign (t-4422)', () => {
    const css = readFileSync(new URL('./usage.css', import.meta.url), 'utf8');
    expect(css).toMatch(/\.shell-usage__pct \{[^}]*white-space: nowrap/);
  });

  it('says a reset short: the time today, the weekday and time this week, the date later (t-4422)', () => {
    const at = new Date(2026, 11, 7, 12, 0).getTime();
    const time = (ms: number) => new Intl.DateTimeFormat('en', { hour: 'numeric', minute: '2-digit' }).format(ms).replace(/\s/g, '\u00a0');
    expect(resetShortText(at + 3_600_000, at)).toBe(time(at + 3_600_000));
    expect(resetShortText(at + 2 * 86_400_000, at)).toBe(`Wed\u00a0${time(at + 2 * 86_400_000)}`);
    expect(resetShortText(at + 9 * 86_400_000, at)).toMatch(/^Dec\u00a016,?\u00a0/);
    // One piece: a narrow cell breaks only between "Resets" and it.
    expect(resetShortText(at + 2 * 86_400_000, at)).not.toMatch(/ /);
  });

  it('gives a project row its unit, and says when no project has used tokens yet (t-5503)', () => {
    const Second = usagePlace.Second!;
    expect(draw(<Second {...props()} />)).toContain('2 agents · 3M tokens');
    const idle = fleet.map((a) => ({ ...a, tokens: 0 }));
    const quiet = { ...props(), state: { ...state, fleet: idle } };
    const list = draw(<Second {...quiet} />);
    expect(list).toContain('2 agents · no tokens yet');
    expect(list).not.toMatch(/agents? · 0</);
    const main = draw(<usagePlace.Main {...quiet} />);
    expect(main).toContain('No tokens used yet');
    expect(main).not.toContain('shell-usage__bars');
    expect(main).not.toContain('data-usage-leader');
    for (const lang of ['en', 'tr'] as const) {
      setLanguage(lang);
      for (const k of ['shell-usage-project-line', 'shell-usage-project-line-none', 'shell-usage-tokens-none']) expect(t(k, { count: 2, total: 3_000_000, tokens: '3M' }), `${lang} ${k}`).not.toBe(k);
    }
  });

  // F519061 (t-13705): a chosen project whose agents reported no tokens says so in its head, as its row does, never "0 tokens".
  it('says a chosen project with no tokens reported yet has none yet, never 0', () => {
    const idle = fleet.map((a) => ({ ...a, tokens: 0 }));
    const quiet = { ...props('project:shop-api'), state: { ...state, fleet: idle } };
    const head = /<header class="shell-usage__head">([\s\S]*?)<\/header>/.exec(draw(<usagePlace.Main {...quiet} />))?.[1] ?? '';
    expect(head.replace(/<[^>]+>/g, '')).not.toMatch(/\b0 tokens/);
    expect(head).toContain('no tokens yet');
  });

  it('shows a chosen project with its agents', () => {
    const html = draw(<usagePlace.Main {...props('project:shop-api')} />);
    expect(html).toContain('Plans it may use');
    expect(html).toContain('claude-code · sky');
    expect(usagePlace.itemLabel?.(state, 'project:shop-api')).toBe('shop-api');
  });
});


describe('Plans it may use', () => {
  it('names a grouped plan by its group and any other by its machine, and keeps a kept route it does not know', () => {
    const plans = plansOf(view(), words, fleet, machines);
    expect(plans.map(routeOf)).toEqual(['laptop/codex', 'team-max', 'win/codex']);
    expect(chipRoutes(plans, ['team-max', 'old-group']).map((c) => c.route)).toEqual(['laptop/codex', 'old-group', 'team-max', 'win/codex']);
  });
  it('turns one chip on or off, the list sorted and each once', () => {
    expect(toggled(['team-max'], 'laptop/codex')).toEqual(['laptop/codex', 'team-max']);
    expect(toggled(['laptop/codex', 'team-max'], 'team-max')).toEqual(['laptop/codex']);
  });
});
