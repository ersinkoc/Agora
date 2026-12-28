import { InitialConnection } from '../net/agentLife';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import { setLanguage, t } from '../i18n';
import { demoAgents, demoApprovals, demoBoards, demoMachines } from '../fixtures';
import type { PanelState } from '../layout/panels';
import type { HostActions } from '../layout/builtinPanels';
import type { MachineModel } from '../net/view';
import { Icon, type IconName } from '../components/Icon';
import { LUCIDE } from '../components/iconSet';
import { loadBarVariant, loadPlace, parsePlace, savePlace } from './nav';
import { homeNeedsItem, needsCount } from '../net/homeQueue';
import { PLACES } from './places';
import { machineOrder, machineRole } from './MachinesPlace';
import { Details } from '../components/Inspector';
import { Shell } from './Shell';
import type { PlaceProps } from './place';

beforeEach(() => setLanguage('en'));

const kv = () => { const m = new Map<string, string>(); return { getItem: (k: string) => m.get(k) ?? null, setItem: (k: string, v: string) => void m.set(k, v) }; };

const state = (over: Partial<PanelState> = {}): PanelState => ({
  fleet: demoAgents, machines: demoMachines as MachineModel[], approvals: demoApprovals, attention: [], changed: [], messages: [], boards: [], projects: [],
  now: 0, link: 'live', ...over,
});

describe('the shell places', () => {
  it('lists the places in the bar order, Settings at the foot', () => {
    expect(PLACES.map((p) => p.id)).toEqual(['home', 'agents', 'board', 'chat', 'usage', 'machines', 'office', 'settings']);
    expect(PLACES.filter((p) => p.foot).map((p) => p.id)).toEqual(['settings']);
  });
  it('names every place in English and Turkish', () => {
    for (const lang of ['en', 'tr'] as const) {
      setLanguage(lang);
      for (const p of PLACES) expect(t(p.labelKey), `${lang} ${p.labelKey}`).not.toBe(p.labelKey);
    }
  });
  it('counts what needs you once: an agent with a request is one thing, not two', () => {
    const waiting = demoAgents.find((a) => a.id === demoApprovals[0]?.agentId);
    expect(waiting).toBeDefined();
    const s = state({ fleet: demoAgents.map((a) => (a.id === waiting?.id ? { ...a, state: 'needs-you' as const } : { ...a, state: 'working' as const })) });
    expect(needsCount(s)).toBe(1);
    expect(needsCount({ ...s, approvals: [] })).toBe(1);
    expect(needsCount({ fleet: s.fleet.map((a) => ({ ...a, state: 'working' as const })), approvals: [] })).toBe(0);
  });
});

describe('where the shell is', () => {
  it('remembers the place and falls back to Home for anything else', () => {
    const store = kv();
    expect(loadPlace(store)).toBe('home');
    savePlace('board', undefined, { ...store, removeItem: () => {} });
    expect(loadPlace(store)).toBe('board');
    store.setItem('agora.shell.place', 'nowhere');
    expect(loadPlace(store)).toBe('home');
    expect(parsePlace('machines')).toBe('machines');
  });
  it('draws the icon bar icons only unless the names were chosen (ADR-0024 Amendment D move 1)', async () => {
    expect(['labels', 'icons']).toContain(loadBarVariant(kv()));
    // A fresh module each time: the variant is read once per visit.
    const fresh = async (stored: string | null) => {
      vi.resetModules();
      const nav = await import('./nav');
      const store = kv(); if (stored !== null) store.setItem('agora.shell.bar', stored);
      return nav.loadBarVariant(store);
    };
    expect(await fresh(null)).toBe('icons');
    expect(await fresh('icons')).toBe('icons');
    expect(await fresh('labels')).toBe('labels'); // a browser that chose the names keeps them
    expect(await fresh('junk')).toBe('icons');
  });
});

describe('the Machines place', () => {
  const m = (id: string, over: Partial<MachineModel> = {}): MachineModel => ({ id, name: id, os: 'linux', online: true, agentsRunning: 0, lastSeenMs: 0, ...over });
  it('puts the hub first, then a standby, then online machines before offline ones, by name', () => {
    const list = [m('zeta'), m('alpha', { online: false }), m('standby', { following: {} as MachineModel['following'] }), m('beta'), m('hub', { hubLocal: true })];
    expect(machineOrder(list).map((x) => x.id)).toEqual(['hub', 'standby', 'beta', 'zeta', 'alpha']);
    expect(machineRole(list[4] as MachineModel)).toBe('hub');
    expect(machineRole(list[0] as MachineModel)).toBe('machine');
  });
});

describe('the frame', () => {
  const props = (place: PlaceProps['nav']['place']): PlaceProps => ({
    state: state(), sources: {}, actions: {} as HostActions, nav: { place, go: () => {} },
    host: { workspace: () => null, panel: () => null, agentList: () => null },
  });
  it.each(['home', 'agents', 'board', 'chat', 'usage', 'machines', 'office'] as const)('waits for the first view in %s and its side panels', (place) => {
    const p = { ...props(place), state: state({ fleet: [], machines: [], approvals: [], link: 'connecting' }) };
    const details = <Details tab="needs" attention={[]} approvals={[]} changed={[]} boards={[]} messages={[]} onOpen={() => {}} />;
    const draw = (initial?: 'connecting' | 'offline') => renderToStaticMarkup(
      <InitialConnection.Provider value={initial}>
        <Shell places={PLACES} props={{ ...p, state: { ...p.state, link: initial ?? 'live' } }} start={null} end={null} aside={details} />
      </InitialConnection.Provider>,
    );
    for (const initial of ['connecting', 'offline'] as const) {
      const html = draw(initial);
      const line = place === 'home' ? (initial === 'offline' ? 'fleet-offline-title' : 'fleet-loading')
        : initial === 'offline' ? 'link-offline' : 'loading-label';
      expect(html).toContain(t(line));
      expect(html.includes('class="shell-side"')).toBe(place !== 'office');
      expect(html).not.toContain(t('attention-empty'));
      expect(html).not.toContain('kit-empty__title');
    }
    const folded = renderToStaticMarkup(<InitialConnection.Provider value="connecting">
      <Shell places={PLACES} props={p} side={false} start={null} end={null} />
    </InitialConnection.Provider>);
    expect(folded).not.toContain('class="shell-side"');
    expect(renderToStaticMarkup(details)).toContain(t('attention-empty'));
  });
  it('takes a badge from a place\'s hook, and a place\'s own fact to the status bar', () => {
    const places = PLACES.map((p) => (p.id === 'usage' ? { ...p, tone: 'warn' as const, count: undefined, useCount: () => 2, Status: () => <b>plan fact</b> } : p));
    const html = renderToStaticMarkup(<Shell places={places} props={props('home')} start={null} end={null} />);
    expect(html).toContain('aria-label="Usage, 2"');
    expect(html).toMatch(/<footer class="shell-status"[^]*<b>plan fact<\/b>[^]*<\/footer>/);
  });
  it('marks the current place, badges its count and shows its name in the breadcrumb', () => {
    const html = renderToStaticMarkup(<Shell places={PLACES} props={props('machines')} start={null} end={null} />);
    expect(html).toContain('aria-current="page" aria-label="Machines"');
    expect(html).toMatch(/aria-label="Agents, \d+"/);
    // A path of one step says what the page's own title says: it is read out, not drawn (t-15766).
    expect(html).toContain('class="shell-crumb sr-only"');
    expect(html).toContain('data-place="machines"');
  });
});

// t-5390 (UI round 9, finding 2): with the link down nothing says a machine is online, and Retry is offered once, in the offline banner.
describe('while the link is down', () => {
  const props = (place: PlaceProps['nav']['place'], over: Partial<PanelState>, offlineSince?: number, retry?: () => void): PlaceProps => ({
    state: state(over), sources: {}, actions: (retry ? { retry } : {}) as HostActions, nav: { place, go: () => {} },
    host: { workspace: () => null, panel: () => null, agentList: () => null, ...(offlineSince !== undefined ? { offlineSince } : {}) },
  });
  const footer = (html: string) => /<footer class="shell-status"[^]*?<\/footer>/.exec(html)?.[0] ?? '';
  const since = new Date(2026, 11, 9, 14, 2).getTime();
  const time = new Intl.DateTimeFormat('en', { timeStyle: 'short' }).format(since);
  it('the status bar says Offline and the time the window last heard from the hub, through each retry, with a hollow dot', () => {
    const live = footer(renderToStaticMarkup(<Shell places={PLACES} props={props('home', {})} start={null} end={null} />));
    expect(live).toContain('shell-dot shell-dot--on');
    for (const link of ['offline', 'connecting'] as const) {
      const down = footer(renderToStaticMarkup(<Shell places={PLACES} props={props('home', { link }, since)} start={null} end={null} />));
      expect(down).toContain(t('shell-status-offline', { time }));
      expect(down).not.toContain('online');
      expect(down).not.toContain('shell-dot--on');
    }
  });
  it('a window that never had the hub says it is connecting, not offline', () => {
    const html = footer(renderToStaticMarkup(<Shell places={PLACES} props={props('home', { link: 'connecting', machines: [] }, since)} start={null} end={null} />));
    expect(html).toContain(t('shell-link-connecting'));
    expect(html).not.toContain(t('shell-link-offline'));
  });
  it('the Agents list\'s offline card offers Retry', () => {
    const Second = PLACES.find((p) => p.id === 'agents')?.Second;
    if (!Second) throw new Error('no Agents list');
    const html = renderToStaticMarkup(<Second {...props('agents', { link: 'offline' }, since, () => {})} />);
    expect(html).toContain('data-offline-card');
    expect(html.match(new RegExp(t('link-retry'), 'g'))?.length).toBe(1);
  });
});

describe('the icon set', () => {
  it('draws every icon from one set (Lucide), the systems a machine runs excepted', () => {
    const own = ['windows', 'apple', 'linux', 'osLinux', 'osMac', 'osWindows'];
    for (const name of Object.keys(LUCIDE) as IconName[]) expect(renderToStaticMarkup(<Icon name={name} />)).toContain('viewBox="0 0 24 24"');
    for (const name of own as IconName[]) expect(renderToStaticMarkup(<Icon name={name} />)).toContain('viewBox="0 0 16 16"');
  });
});

describe('the Board place', () => {
  const Main = PLACES.find((p) => p.id === 'board')?.Main;
  const props = (item?: string): PlaceProps => ({
    state: state({ boards: demoBoards }), sources: {}, actions: {} as HostActions, nav: { place: 'board', item, go: () => {} },
    host: { workspace: () => null, panel: () => null, agentList: () => null },
  });
  it('shows the chosen project its own title and its Overview first, with its tabs under the title', () => {
    if (!Main) throw new Error('no Board place');
    const html = renderToStaticMarkup(<Main {...props('demo-login')} />);
    expect(html).toContain('class="shell-main__title">login-fix</h2>');
    expect(html).toContain('data-project-overview');
    expect(html).toMatch(/aria-current="page" data-tab="overview"/);
    expect(html).not.toContain('Run the API suite against the new schema');
  });
  it('names a shared project as Home does, not after one machine\'s folder (t-3963)', () => {
    const place = PLACES.find((p) => p.id === 'board');
    const Second = place?.Second;
    if (!Main || !Second || !place?.itemLabel) throw new Error('no Board place');
    const boards = demoBoards.map((b) => (b.projectId === 'demo-login' ? { ...b, project: 'desk-login-fix' } : b));
    const named = (item?: string): PlaceProps => ({ ...props(item), state: state({ boards }) });
    for (const html of [renderToStaticMarkup(<Second {...named()} />), renderToStaticMarkup(<Main {...named('demo-login')} />), renderToStaticMarkup(<Main {...named()} />)]) {
      expect(html).toContain('login-fix');
      expect(html).not.toContain('desk-login-fix');
    }
    expect(place.itemLabel(state({ boards }), 'demo-login')).toBe('login-fix');
    // A project without an open agent keeps the board's own name.
    expect(place.itemLabel(state({ boards, fleet: [] }), 'demo-login')).toBe('desk-login-fix');
  });
  it('counts the tasks in progress for the icon bar, across the shared boards', () => {
    expect(PLACES.find((p) => p.id === 'board')?.count?.(state({ boards: demoBoards }))).toBe(3);
  });
  it('says under each board row how many tasks it has and how many are being done (t-4357, was the t-3845 counts)', () => {
    const Second = PLACES.find((p) => p.id === 'board')?.Second;
    if (!Second) throw new Error('no Board place');
    const html = renderToStaticMarkup(<Second {...props('demo-login')} />);
    const login = demoBoards.find((b) => b.projectId === 'demo-login');
    const count = login?.tasks.length ?? 0;
    const doing = login?.tasks.filter((x) => x.status === 'claimed').length ?? 0;
    expect(doing).toBeGreaterThan(0);
    expect(html).toContain(t('shell-board-project-line', { count, doing }));
    expect(html).not.toContain('shell-board-counts');
    expect(t('shell-board-project-line', { count: 1, doing: 0 })).toBe('1 task · 0 doing');
  });
});

describe('the Team chat place', () => {
  it('draws each agent\'s avatar from its kind, also where only its name says it (t-3845: no "?")', () => {
    const Second = PLACES.find((p) => p.id === 'chat')?.Second;
    if (!Second) throw new Error('no Team chat place');
    const fleet = demoAgents.map((a) => (a.id === 'a1' || a.id === 'a4' ? { ...a, unreadMessages: 1 } : a));
    expect(fleet.find((a) => a.id === 'a1')?.kind).toBeUndefined();
    // t-4360: an agent's row is the one its unread chip chose (the rooms and conversations have no avatar).
    for (const [item, name] of [['a1', 'claude · amber'], ['a4', 'wrongstack · rose']] as const) {
      const html = renderToStaticMarkup(<Second state={state({ fleet, messages: [] })} sources={{}} actions={{} as HostActions} nav={{ place: 'chat', item, go: () => {} }}
        host={{ workspace: () => null, panel: () => null, agentList: () => null }} />);
      expect(html).toContain(name);
      expect(html).toContain('kit-avatar');
      expect(html).not.toMatch(/kit-avatar[^>]*>\?</);
    }
  });
});

describe('the Home place', () => {
  // t-11053 (ADR-0024 Amendment C): Home's list is the queue, and its main area shows the chosen request alone, never a second copy of the list.
  it('shows the chosen request alone, with no "more in Needs you" and no other request', () => {
    const Main = PLACES.find((p) => p.id === 'home')?.Main;
    if (!Main) throw new Error('no Home place');
    const first = demoApprovals[0];
    if (!first) throw new Error('no demo request');
    const second = { ...first, id: 'demo/2', localId: '2', agentId: 'a2', agentName: 'codex · teal', action: 'Run npm test', detail: '' };
    const html = renderToStaticMarkup(<Main state={state({ approvals: [first, second] })} sources={{}} actions={{ answers: { status: () => 'ready' } } as unknown as HostActions}
      nav={{ place: 'home', item: homeNeedsItem(first.id), go: () => {} }} host={{ workspace: () => null, panel: () => null, agentList: () => null }} />);
    expect(html).toContain('data-needs-page');
    expect(html).not.toContain('more in Needs you');
    expect(html).not.toContain('Run npm test');
  });
});
