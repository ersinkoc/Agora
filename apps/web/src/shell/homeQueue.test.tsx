// @vitest-environment jsdom
// t-11053 (ADR-0024 Amendment C, concept A): Home's list is the queue: Needs you, Review, Unread messages, then the Overview, each group only when
// it holds something. A report opens whole with the Board's own Read report, Accept and Return to Backlog; an unread row goes to Team chat; once
// chosen, the Overview stays while a request arrives; under a request only the agents at work are listed, never one that waits.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import type { PanelState } from '../layout/panels';
import type { HostActions } from '../layout/builtinPanels';
import { BoardReviewContext } from '../components/BoardReview';
import { CloseAgentContext } from '../components/CloseAgent';
import { HOME_NEEDS_ALL, HOME_OVERVIEW, homeNeedsItem, homeReviewItem } from '../net/homeQueue';
import { closeAsk } from '../net/closeAgent';
import type { ApprovalModel, BoardModel, BoardTaskModel, MessageModel } from '../net/view';
import { PLACES } from './places';
import { Shell } from './Shell';
import type { PlaceProps } from './place';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
vi.mock('../terminal/TerminalView', () => ({ TerminalView: () => null }));

let host: HTMLElement;
let root: Root;
beforeEach(() => {
  setLanguage('en');
  localStorage.clear();
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  document.body.replaceChildren();
});

const agent = (id: string, over: Partial<AgentTileModel> = {}): AgentTileModel =>
  ({ id, name: `claude · ${id}`, accent: 'var(--agent-teal)', kind: 'claude', machine: 'laptop', machineId: 'n1', workspace: 'w', project: 'shop', projectId: 'shop', state: 'working', preview: '', terminal: true, ...over });
const ask = (id: string, agentId: string, expiresAtMs = 0): ApprovalModel =>
  ({ id, node: 'n1', localId: id, agentId, agentName: `claude · ${agentId}`, machineName: 'laptop', action: 'run_command', detail: 'cargo test', expiresAtMs }) as ApprovalModel;
const report: BoardTaskModel = { id: 'shop:t-7', taskId: 't-7', title: 'Fix the login redirect', status: 'review', owner: 'codex · rose', review: { revision: 3, state: 'pending' } };
const board = (tasks: BoardTaskModel[]): BoardModel => ({ projectId: 'shop', project: 'shop', folders: [], leases: [], tasks });
const fleet = [agent('amber', { state: 'needs-you' }), agent('sky'), agent('teal'), agent('rose', { state: 'idle', unreadMessages: 1, unreadSinceMs: 0 })];
const talk: MessageModel = { from: 'sky', fromId: 'sky', to: 'rose', toId: 'rose', body: 'hi', atMs: 5, crossMachine: false };

type Go = PlaceProps['nav']['go'];
const review = { read: vi.fn(), decide: vi.fn() };
const draw = ({ item, approvals = [ask('r1', 'amber', 1000)], boards = [board([report])], messages = [talk], agents = fleet, go = vi.fn<Go>(), side = true }:
  { item?: string; approvals?: ApprovalModel[]; boards?: BoardModel[]; messages?: MessageModel[]; agents?: AgentTileModel[]; go?: ReturnType<typeof vi.fn<Go>>; side?: boolean } = {}) => {
  const state: PanelState = { fleet: agents, machines: [], approvals, attention: [], changed: [], messages, boards, projects: [], now: 0, link: 'live' };
  const actions = { openAgent: vi.fn(), openFromHome: vi.fn(), resolve: vi.fn(() => true) } as unknown as HostActions;
  const props: PlaceProps = { state, sources: {}, actions, nav: { place: 'home', item, go }, host: { workspace: () => null, panel: () => null, agentList: () => null } };
  act(() => root.render(<CloseAgentContext.Provider value={async () => undefined}><BoardReviewContext.Provider value={review}><Shell places={PLACES} props={props} start={null} end={null} side={side} /></BoardReviewContext.Provider></CloseAgentContext.Provider>));
  return { go, actions };
};
const list = () => host.querySelector('[data-home-queue]') as HTMLElement;
const main = () => host.querySelector('main') as HTMLElement;
const groups = () => [...list().querySelectorAll('.kit-group')].map((g) => [g.querySelector('.kit-group__label')?.textContent, g.querySelector('.kit-count')?.textContent]);
const rowNamed = (text: string) => [...list().querySelectorAll<HTMLElement>('.kit-row')].find((r) => r.textContent?.includes(text));

describe("Home's queue", () => {
  it('only counts the machines with agents when there are running agents', () => {
    const facts = (agents: AgentTileModel[]) => {
      draw({ agents, approvals: [], boards: [], messages: [] });
      return list().querySelector('[data-overview] .kit-row__sub')?.textContent;
    };
    expect(facts([])).toBe('No agents running');
    expect(facts([agent('a', { closed: true })])).toBe('No agents running');
    expect(facts([agent('a')])).toBe('1 agent on 1 machine');
    expect(facts([agent('a'), agent('b')])).toBe('2 agents on 1 machine');
    expect(facts([agent('a'), agent('b', { machineId: 'n2' })])).toBe('2 agents on 2 machines');
    act(() => setLanguage('tr'));
    try { expect(facts([])).toBe('Çalışan ajan yok'); } finally { act(() => setLanguage('en')); }
  });

  it('says how many requests stand under the agents it counts, only where the numbers differ (t-19180)', () => {
    const note = () => list().querySelector('.kit-group__note')?.textContent;
    draw();
    expect(note()).toBeUndefined();
    draw({ approvals: [ask('r1', 'amber', 1000), ask('r2', 'amber', 2000), ask('r3', 'amber', 3000)] });
    expect(groups()[0]).toEqual(['Needs you', '1']);
    expect(note()).toBe('· 3 requests');
    draw({ approvals: [] }); // an agent that waits in its terminal asks for nothing here
    expect(note()).toBeUndefined();
  });

  it('lists Needs you, Review and Unread under their counts, then the Overview row last', () => {
    draw({ item: homeNeedsItem('r1') });
    expect(groups()).toEqual([['Needs you', '1'], ['Review', '1'], ['Unread messages', '1']]);
    const rows = [...list().querySelectorAll('.kit-row')];
    expect(rows.at(-1)?.hasAttribute('data-overview')).toBe(true);
    expect(rows.at(-1)?.textContent).toContain('Overview');
    expect(list().querySelector('.kit-count--needs')?.textContent).toBe('1');
  });

  it('keeps the request time beside the machine on the second line, leaving the agent name its own line', () => {
    const machineName = 'Production quality assurance workstation';
    draw({ approvals: [{ ...ask('r1', 'amber', Date.now() + 120_000), machineName }] });
    const row = rowNamed('claude · amber');
    const sub = row?.querySelector('.kit-row__sub');
    expect(sub?.querySelector('[title]')?.getAttribute('title')).toContain(machineName);
    expect(sub?.querySelector('[data-ask-left]')?.textContent).toContain('left');
  });

  it('says what the agent wants whole, and cuts only a long machine name (t-15741)', () => {
    act(() => setLanguage('tr'));
    try {
      draw({ approvals: [{ ...ask('r1', 'amber'), action: 'Edit', machineName: 'Production quality assurance workstation' }] });
      const wish = rowNamed('claude · amber')?.querySelector('[data-home-wish]');
      expect(wish?.lastChild?.textContent).toBe('bir dosyayı değiştirmek istiyor');
      expect(wish?.className).toContain('whitespace-normal');
      expect(wish?.className).not.toMatch(/truncate|line-clamp/);
      expect(wish?.querySelector('.middle-ellipsis')?.textContent).toBe('Production quality assurance workstation');
    } finally { act(() => setLanguage('en')); }
  });

  it('leaves out a group with nothing in it, and has no projects or machines of its own', () => {
    draw({ item: HOME_OVERVIEW, approvals: [], boards: [], messages: [] });
    // Only amber, which waits in its terminal, and the Overview: no Review and no Unread group.
    expect(groups()).toEqual([['Needs you', '1']]);
    expect(list().querySelectorAll('.kit-row')).toHaveLength(2);
    expect(list().querySelector('[data-shell-project]')).toBeNull();
  });

  it('opens a report whole: who reported what, its Review state, and the Board’s own Read report', () => {
    // t-16411: with only reports waiting, Home opens its Overview (no longer the first report by itself); each report is one press away,
    // its row in the list, and a press opens it whole.
    const { go } = draw({ approvals: [], agents: fleet.map((a) => (a.state === 'needs-you' ? { ...a, state: 'idle' as const } : a)) });
    expect(go).not.toHaveBeenCalled();
    expect(rowNamed('Overview')?.getAttribute('aria-current')).toBe('true');
    act(() => rowNamed('Fix the login redirect')?.click());
    expect(go).toHaveBeenCalledWith('home', homeReviewItem('shop:t-7'));
    draw({ item: homeReviewItem('shop:t-7'), approvals: [] });
    expect(main().querySelector('h2')?.textContent).toBe('Fix the login redirect');
    expect(main().textContent).toContain('shop · codex · rose');
    expect([...main().querySelectorAll('button')].map((b) => b.textContent)).toContain('Read report');
    expect(rowNamed('Fix the login redirect')?.getAttribute('aria-current')).toBe('true');
  });

  it('lists no report this window cannot decide', () => {
    const { go } = draw({ approvals: [], agents: fleet.map((a) => (a.state === 'needs-you' ? { ...a, state: 'idle' as const } : a)), boards: [{ ...board([report]), frozen: true }] });
    // Home falls back to its Overview without writing it as a choice (a request that comes next still opens).
    expect(go).not.toHaveBeenCalled();
    expect(rowNamed('Overview')?.getAttribute('aria-current')).toBe('true');
    expect(groups().map((g) => g[0])).not.toContain('Review');
  });

  it('goes to Team chat from an unread row, never draws the talk here', () => {
    const { go } = draw({ item: HOME_OVERVIEW });
    act(() => rowNamed('1 unread')?.click());
    expect(go).toHaveBeenLastCalledWith('chat', expect.stringContaining('rose'));
    expect(host.querySelector('[data-home-unread-more]')).toBeNull();
  });

  it('lists the latest five unread and links Team chat for the rest, under the head with Team chat\'s count', () => {
    const readers = Array.from({ length: 7 }, (_, i) => agent(`r${i}`, { state: 'idle', unreadMessages: 1, unreadSinceMs: 0 }));
    const talks = readers.map((a, i): MessageModel => ({ from: 'sky', fromId: 'sky', to: a.id, toId: a.id, body: 'hi', atMs: 10 + i, crossMachine: false }));
    const { go } = draw({ item: HOME_OVERVIEW, approvals: [], boards: [], messages: talks, agents: [agent('sky'), ...readers] });
    expect(groups()).toEqual([['Unread messages', '7']]);
    expect([...list().querySelectorAll('.kit-row__sub')].filter((x) => x.textContent === '1 unread')).toHaveLength(5);
    const more = host.querySelector<HTMLButtonElement>('[data-home-unread-more]');
    expect(more?.textContent).toBe('Open Team chat');
    act(() => more?.click());
    expect(go).toHaveBeenLastCalledWith('chat');
  });

  it('keeps the Overview once chosen while a request waits, and shows its agents without a request card', () => {
    const { go } = draw({ item: HOME_OVERVIEW });
    expect(go).not.toHaveBeenCalled();
    expect(main().querySelector('[data-home-head]')).not.toBeNull();
    expect(main().textContent).not.toContain('Allow');
    const titles = () => [...main().querySelectorAll('.fleet-home-group__title')].map((h) => h.firstChild?.textContent);
    // The maintainer's (b), 2026-12-20: with the list open beside it, the Overview starts at Working (the list's first rows are what
    // needs you), and the head's "1 needs you" opens the first request.
    expect(titles()[0]).toBe('Working');
    expect(titles()).not.toContain('Needs you');
    const link = main().querySelector<HTMLButtonElement>('[data-home-needs-link]');
    expect(link?.textContent).toBe('1 needs you');
    act(() => link?.click());
    expect(go).toHaveBeenCalledWith('home', homeNeedsItem('r1'));
    // With the list folded, the group is back and the words are text again.
    draw({ item: HOME_OVERVIEW, side: false });
    expect(titles().slice(0, 2)).toEqual(['Needs you', 'Working']);
    expect(main().querySelector('[data-home-needs-link]')).toBeNull();
    expect(main().querySelector('[data-home-head]')?.textContent).toContain('1 needs you');
  });

  it("opens an agent that waits in its terminal from the head's link when it is first", () => {
    const { actions } = draw({ item: HOME_OVERVIEW, approvals: [] });
    act(() => main().querySelector<HTMLButtonElement>('[data-home-needs-link]')?.click());
    expect(actions.openAgent).toHaveBeenCalledWith('amber');
  });

  it('lists under a request only the agents at work, never the one that waits', () => {
    draw({ item: homeNeedsItem('r1') });
    const working = main().querySelector('[data-home-working]') as HTMLElement;
    expect(working.querySelector('.kit-count')?.textContent).toBe('2');
    expect(working.textContent).toContain('claude · sky');
    expect(working.textContent).not.toContain('claude · amber');
    // ADR-0024 Amendment D, move 4 (t-12121): they are Working cards now, and Close from a card's menu asks right here.
    expect(working.querySelectorAll('[data-working-card]').length).toBe(2);
    act(() => closeAsk.ask('sky', 'row'));
    expect(document.querySelectorAll('[data-close-keep]').length).toBe(1);
    act(() => closeAsk.cancel());
  });

  it('counts beside Working those whose machine is away, and keeps their cards (F518767)', () => {
    const away = (...ids: string[]) => fleet.map((a) => (ids.includes(a.id) ? { ...a, away: true } : a));
    const under = (agents: AgentTileModel[]) => {
      draw({ item: homeNeedsItem('r1'), agents });
      const g = main().querySelector('[data-home-working]') as HTMLElement;
      return [g.querySelector('.kit-count')?.textContent, g.querySelector('[data-working-away]')?.textContent, g.querySelectorAll('[data-working-card]').length];
    };
    expect([under(fleet), under(away('sky')), under(away('sky', 'teal'))]).toEqual([['2', undefined, 2], ['1', '1 away', 2], [undefined, '2 away', 2]]);
    const overview = (agents: AgentTileModel[]) => {
      draw({ item: HOME_OVERVIEW, agents });
      const title = [...main().querySelectorAll('.fleet-home-group__title')].find((h) => h.firstChild?.textContent === 'Working');
      return [title?.querySelector('.fleet-home-group__count')?.textContent, title?.querySelector('[data-working-away]')?.textContent];
    };
    expect([overview(fleet), overview(away('sky')), overview(away('sky', 'teal'))]).toEqual([['2', undefined], ['1', '1 away'], [undefined, '2 away']]);
  });

  it('goes back to the page of every request once the chosen request is gone', () => {
    const { go } = draw({ item: homeNeedsItem('gone'), approvals: [ask('r2', 'amber', 5000)] });
    expect(go).toHaveBeenCalledWith('home', undefined, true);
  });
});

// The maintainer's Q1 (2026-12-20, t-11691): Needs you's head opens every request as a full card on one page, beside the one-at-a-time queue.
describe("Home's Needs you, every request at once", () => {
  const two = [ask('r1', 'amber', 1000), ask('r2', 'sky', 5000)];
  const cards = () => [...main().querySelectorAll('section.approval-req')];
  it("is the head's All, which writes #/home/needs and marks itself current there", () => {
    const { go } = draw({ item: homeNeedsItem('r1'), approvals: two });
    const all = list().querySelector<HTMLButtonElement>('[data-home-needs-all]')!;
    expect(all.textContent).toBe('All');
    expect(all.getAttribute('aria-description')).toBe('Show every request as a card');
    expect(all.hasAttribute('aria-label')).toBe(false);
    expect(all.hasAttribute('aria-current')).toBe(false);
    act(() => all.click());
    expect(go).toHaveBeenCalledWith('home', HOME_NEEDS_ALL);
    draw({ item: HOME_NEEDS_ALL, approvals: two, go });
    expect(list().querySelector('[data-home-needs-all]')?.getAttribute('aria-current')).toBe('page');
  });

  it('shows every request as a card with its answers, and stays there (no jump to the first request)', () => {
    const { go } = draw({ item: HOME_NEEDS_ALL, approvals: two });
    expect(main().querySelector('[data-home-needs-page]')).not.toBeNull();
    expect(main().querySelector('h2')?.textContent).toBe('Needs you');
    expect(cards()).toHaveLength(2);
    expect(cards().every((c) => c.textContent?.includes('Allow'))).toBe(true);
    expect(go).not.toHaveBeenCalled();
  });

  it('says all is calm when the last request is answered, and stays', () => {
    const { go } = draw({ item: HOME_NEEDS_ALL, approvals: [] });
    expect(cards()).toHaveLength(0);
    expect(main().textContent).toContain('Nothing needs you');
    expect(go).not.toHaveBeenCalled();
  });
});
