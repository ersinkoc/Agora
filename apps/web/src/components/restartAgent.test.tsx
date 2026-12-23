// @vitest-environment jsdom
// t-4126: a pane's Restart… (docs/ux/shell-chrome.md): the close confirm in its restart form stops the agent, waits to see it closed, then
// opens the start window with what the agent ran with chosen in it (never its launch options). A failed stop opens nothing.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { AgentTileModel } from '../model';
import { closeAsk } from '../net/closeAgent';
import { heldSession, restartPlan, RESTART_WAIT_MS, type RestartPlan } from '../net/restartAgent';
import type { SessionRow } from '../net/sessions';
import type { MachineModel } from '../net/view';
import { CloseAgentContext, CloseConfirm, RestartAgentContext, type RestartAgent } from './CloseAgent';
import { StartAgent, type KindChoice } from './StartAgent';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); localStorage.clear(); closeAsk.cancel(); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); closeAsk.cancel(); document.body.replaceChildren(); vi.useRealTimers(); });

const agent = (over: Partial<AgentTileModel> = {}): AgentTileModel => ({ id: 'n1/a-1', machineId: 'n1', name: 'one', accent: '#fff', machine: 'm', workspace: '/w/shop', state: 'idle', preview: '', terminal: false,
  kind: 'codex', worktree: { path: '/w/shop', branch: 'main' }, ...over });
const flush = () => act(async () => { await Promise.resolve(); await Promise.resolve(); await Promise.resolve(); });
const click = (el: Element | null | undefined) => { if (!el) throw new Error('missing element'); act(() => { (el as HTMLElement).click(); }); };
const byText = (text: string, scope: ParentNode = document) => [...scope.querySelectorAll('button')].find((b) => b.textContent?.trim() === text);
const confirmBox = () => document.querySelector('[role=alertdialog]') as HTMLElement | null;

describe('what a restart starts again (net/restartAgent.ts)', () => {
  it('takes the machine, folder, kind, account and settings, a Shell as the Shell, and nothing for a closed or unplaced agent', () => {
    expect(restartPlan(agent({ account: 'acct-0123456789abcdef', launchSettings: [['model', 'o3']] }), 's-1')).toEqual(
      { node: 'n1', path: '/w/shop', kind: 'codex', account: 'acct-0123456789abcdef', settings: [['model', 'o3']], session: 's-1' });
    expect(restartPlan(agent({ kind: 'claude', hostKind: 'shell' }))?.kind).toBe('shell');
    expect(restartPlan(agent({ closed: true }))).toBeUndefined();
    expect(restartPlan(agent({ worktree: undefined }))).toBeUndefined();
    expect(restartPlan(agent({ machineId: undefined }))).toBeUndefined();
    expect(restartPlan(agent({ kind: undefined }))).toBeUndefined();
  });
  it('finds the conversation the agent holds by its id on the machine, only while it holds it', () => {
    const rows: SessionRow[] = [
      { id: 's-other', title: '', startedAtMs: 1, updatedAtMs: 1, state: 'running', agentId: 'a-2' },
      { id: 's-free', title: '', startedAtMs: 1, updatedAtMs: 1, state: 'none', agentId: '' },
      { id: 's-mine', title: '', startedAtMs: 1, updatedAtMs: 1, state: 'running', agentId: 'a-1' },
    ];
    expect(heldSession(rows, 'n1/a-1')).toBe('s-mine');
    expect(heldSession(rows, 'n1/a-3')).toBeUndefined();
  });
});

describe('Restart…: the confirm', () => {
  const plan: RestartPlan = { node: 'n1', path: '/w/shop', kind: 'codex', settings: [], session: 's-mine' };
  function draw(a: AgentTileModel, close: (a: AgentTileModel) => Promise<string | undefined>, restart: RestartAgent) {
    act(() => root.render(<CloseAgentContext.Provider value={close}><RestartAgentContext.Provider value={restart}><CloseConfirm agent={a} where="pane" /></RestartAgentContext.Provider></CloseAgentContext.Provider>));
  }

  it('says it restarts, stops, waits to see the agent closed, then opens the start window with the plan read before the stop', async () => {
    const order: string[] = [];
    const close = vi.fn(async () => { order.push('stop'); return undefined; });
    const restart = { plan: vi.fn(async () => { order.push('plan'); return plan; }), open: vi.fn() };
    draw(agent(), close, restart);
    act(() => closeAsk.ask('n1/a-1', 'pane', true));
    expect(confirmBox()?.querySelector('h2')?.textContent).toBe(t('restart-title', { name: 'one' }));
    expect(confirmBox()?.textContent).toContain(t('restart-body'));
    expect(confirmBox()?.textContent).not.toContain(t('close-working'));
    click(byText(t('restart-go')));
    await flush();
    expect(order).toEqual(['plan', 'stop']);
    expect(restart.open).not.toHaveBeenCalled();
    expect(confirmBox()?.textContent).toContain(t('restart-waiting'));
    draw(agent({ closed: true }), close, restart);
    await flush();
    expect(restart.open).toHaveBeenCalledWith(plan);
    expect(confirmBox()).toBeNull();
    expect(closeAsk.get()).toBeUndefined();
  });

  it('warns that a turn under way is lost, as Close agent does', () => {
    draw(agent({ state: 'working' }), async () => undefined, { plan: async () => plan, open: vi.fn() });
    act(() => closeAsk.ask('n1/a-1', 'pane', true));
    expect(confirmBox()?.textContent).toContain(t('close-working'));
  });

  it('shows a failed stop and opens nothing', async () => {
    const restart = { plan: async () => plan, open: vi.fn() };
    draw(agent(), async () => 'node.policy_denied', restart);
    act(() => closeAsk.ask('n1/a-1', 'pane', true));
    click(byText(t('restart-go')));
    await flush();
    expect(confirmBox()?.textContent).toContain(t('restart-failed-prefix', { reason: t('close-failed-policy') }));
    draw(agent({ closed: true }), async () => 'node.policy_denied', restart);
    await flush();
    expect(restart.open).not.toHaveBeenCalled();
  });

  it('never says it was not stopped when the machine may have stopped it (t-13602)', async () => {
    const restart = { plan: async () => plan, open: vi.fn() };
    draw(agent(), async () => 'node.offline', restart);
    act(() => closeAsk.ask('n1/a-1', 'pane', true));
    click(byText(t('restart-go')));
    await flush();
    expect(confirmBox()?.textContent).toContain(t('close-uncertain'));
    expect(confirmBox()?.textContent).not.toContain(t('restart-failed-prefix', { reason: t('close-failed-offline') }));
  });

  it('says when the agent has not stopped after a while, and keeps waiting or closes on the person\'s word', async () => {
    vi.useFakeTimers();
    const restart = { plan: async () => plan, open: vi.fn() };
    draw(agent(), async () => undefined, restart);
    act(() => closeAsk.ask('n1/a-1', 'pane', true));
    click(byText(t('restart-go')));
    await flush();
    act(() => { vi.advanceTimersByTime(RESTART_WAIT_MS); });
    expect(confirmBox()?.textContent).toContain(t('restart-slow'));
    click(byText(t('restart-keep-waiting')));
    expect(confirmBox()?.textContent).toContain(t('restart-waiting'));
    act(() => { vi.advanceTimersByTime(RESTART_WAIT_MS); });
    click(byText(t('restart-close')));
    expect(confirmBox()).toBeNull();
    draw(agent({ closed: true }), async () => undefined, restart);
    await flush();
    expect(restart.open).not.toHaveBeenCalled();
  });

  it('is still Close agent when asked as Close agent', () => {
    draw(agent(), async () => undefined, { plan: async () => plan, open: vi.fn() });
    act(() => closeAsk.ask('n1/a-1', 'pane'));
    expect(confirmBox()?.querySelector('h2')?.textContent).toBe(t('close-title', { name: 'one' }));
    expect(byText(t('restart-go'))).toBeUndefined();
  });
});

describe('Restart…: the start window', () => {
  const machines: MachineModel[] = [{ id: 'n1', name: 'laptop', os: 'linux', online: true, agentsRunning: 0, lastSeenMs: 0 }];
  const KINDS: KindChoice[] = [
    { kind: 'codex', name: 'Codex', installed: true, level: 2, sessions: true, accounts: true, settings: [{ id: 'model', label: 'start-setting-model', values: ['o3', 'o4'], defaultValue: '' }] },
    { kind: 'claude', name: 'Claude Code', installed: true, level: 3 },
  ];
  const rows: SessionRow[] = [
    { id: 's-new', title: 'Newer', startedAtMs: 2, updatedAtMs: 2, state: 'none', agentId: '' },
    { id: 's-mine', title: 'Fix the login', startedAtMs: 1, updatedAtMs: 1, state: 'none', agentId: '' },
  ];
  const accounts = [{ id: 'acct-0000000000000001', label: 'work', status: 'ready' as const, chosen: false }, { id: 'acct-0000000000000002', label: 'home', status: 'ready' as const, chosen: true }];
  const win = () => document.querySelector('[role=dialog][aria-label="Start an agent"]') as HTMLElement;

  it('chooses the agent\'s account, settings and conversation, and leaves its launch options to the person', async () => {
    type OnStart = Parameters<typeof StartAgent>[0]['onStart'];
    const onStart = vi.fn<OnStart>(async () => undefined);
    act(() => root.render(<StartAgent projects={[]} machines={machines} initialNode="n1" initialPath="/w/shop" initialKind="codex"
      again={{ account: 'acct-0000000000000001', settings: [['model', 'o4']], session: 's-mine' }}
      loadKinds={async () => KINDS} loadAccounts={async () => accounts} loadSessions={async () => rows}
      inspect={async (_n, path) => ({ path, projectId: 'p', gitRoot: path, branch: 'main', portable: false })} onStart={onStart} onClose={() => {}} />));
    for (let i = 0; i < 4; i++) await flush();
    if (byText('Use this folder', win())) { click(byText('Use this folder', win())); for (let i = 0; i < 4; i++) await flush(); }
    click(byText('Continue', win()));
    await flush();
    const launch = onStart.mock.calls[0]?.[5];
    expect(onStart.mock.calls[0]?.[2]).toBe('codex');
    expect(launch).toMatchObject({ account: 'acct-0000000000000001', settings: [['model', 'o4']], session: 's-mine', ids: [], confirmed: [] });
  });
});

describe('Restart…: a stop that needs a permission first', () => {
  it('still opens the start window once the agent is closed after the permission', async () => {
    const plan: RestartPlan = { node: 'n1', path: '/w/shop', kind: 'codex', settings: [] };
    const restart = { plan: async () => plan, open: vi.fn() };
    const draw = (a: AgentTileModel) => act(() => root.render(<CloseAgentContext.Provider value={async () => 'approval.grant_required'}><RestartAgentContext.Provider value={restart}><CloseConfirm agent={a} where="pane" /></RestartAgentContext.Provider></CloseAgentContext.Provider>));
    draw(agent());
    act(() => closeAsk.ask('n1/a-1', 'pane', true));
    click(byText(t('restart-go')));
    await flush();
    expect(confirmBox()?.textContent).toContain(t('close-failed-grant'));
    draw(agent({ closed: true }));
    await flush();
    expect(restart.open).toHaveBeenCalledWith(plan);
  });
});

describe('Restart…: review follow-ups (agent-193)', () => {
  it('holds the confirm while a permission is asked, so a second click sends no second stop', async () => {
    const close = vi.fn(async () => 'approval.grant_required');
    act(() => root.render(<CloseAgentContext.Provider value={close}><RestartAgentContext.Provider value={{ plan: async () => ({ node: 'n1', path: '/w/shop', kind: 'codex', settings: [] }), open: vi.fn() }}><CloseConfirm agent={agent()} where="pane" /></RestartAgentContext.Provider></CloseAgentContext.Provider>));
    act(() => closeAsk.ask('n1/a-1', 'pane', true));
    click(byText(t('restart-go')));
    await flush();
    expect(byText(t('restart-go'))?.disabled).toBe(true);
    expect(close).toHaveBeenCalledTimes(1);
  });

  it('lists the conversations once more when the restarted agent\'s one is not free yet, then chooses it', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const machines: MachineModel[] = [{ id: 'n1', name: 'laptop', os: 'linux', online: true, agentsRunning: 0, lastSeenMs: 0 }];
    const KINDS: KindChoice[] = [{ kind: 'codex', name: 'Codex', installed: true, level: 2, sessions: true }];
    const held: SessionRow = { id: 's-mine', title: 'Fix the login', startedAtMs: 1, updatedAtMs: 1, state: 'still-running', agentId: 'a-1' };
    const loadSessions = vi.fn(async () => [held]);
    loadSessions.mockResolvedValueOnce([held]).mockResolvedValueOnce([{ ...held, state: 'none', agentId: '' }]);
    type OnStart = Parameters<typeof StartAgent>[0]['onStart'];
    const onStart = vi.fn<OnStart>(async () => undefined);
    act(() => root.render(<StartAgent projects={[]} machines={machines} initialNode="n1" initialPath="/w/shop" initialKind="codex" again={{ settings: [], session: 's-mine' }}
      loadKinds={async () => KINDS} loadSessions={loadSessions}
      inspect={async (_n, path) => ({ path, projectId: 'p', gitRoot: path, branch: 'main', portable: false })} onStart={onStart} onClose={() => {}} />));
    const win = () => document.querySelector('[role=dialog][aria-label="Start an agent"]') as HTMLElement;
    for (let i = 0; i < 4; i++) await flush();
    if (byText('Use this folder', win())) { click(byText('Use this folder', win())); for (let i = 0; i < 4; i++) await flush(); }
    expect(loadSessions).toHaveBeenCalledTimes(1);
    await act(async () => { await vi.advanceTimersByTimeAsync(2000); });
    for (let i = 0; i < 4; i++) await flush();
    expect(loadSessions).toHaveBeenCalledTimes(2);
    click(byText('Continue', win()));
    await flush();
    expect(onStart.mock.calls[0]?.[5]).toMatchObject({ session: 's-mine' });
  });
});

describe('Restart…: a conversation picked before the delayed reload', () => {
  it.each([
    ['another conversation', 's-other', 's-other'],
    ['a new conversation', '', undefined],
    ['the default', undefined, 's-mine'],
  ] as const)('starts %s after the restart conversation becomes free', async (_label, pick, expected) => {
    vi.useFakeTimers();
    const machines: MachineModel[] = [{ id: 'n1', name: 'laptop', os: 'linux', online: true, agentsRunning: 0, lastSeenMs: 0 }];
    const kinds: KindChoice[] = [{ kind: 'codex', name: 'Codex', installed: true, level: 2, sessions: true }];
    const held: SessionRow = { id: 's-mine', title: 'Fix the login', startedAtMs: 1, updatedAtMs: 1, state: 'still-running', agentId: 'a-1' };
    const other: SessionRow = { ...held, id: 's-other', title: 'Add tests', state: 'none', agentId: '' };
    const loadSessions = vi.fn(async () => [{ ...held, state: 'none' as const, agentId: '' }, other]);
    loadSessions.mockResolvedValueOnce([held, other]);
    const onStart = vi.fn<Parameters<typeof StartAgent>[0]['onStart']>(async () => undefined);
    act(() => root.render(<StartAgent projects={[]} machines={machines} initialNode="n1" initialPath="/w/shop" initialKind="codex" again={{ settings: [], session: 's-mine' }}
      loadKinds={async () => kinds} loadSessions={loadSessions}
      inspect={async (_n, path) => ({ path, projectId: 'p', gitRoot: path, branch: 'main', portable: false })} onStart={onStart} onClose={() => {}} />));
    await flush();
    const win = document.querySelector('[role=dialog][aria-label="Start an agent"]');
    if (!win) throw new Error('Start dialog did not open');
    click(byText('Use this folder', win));
    await flush();
    const radio = (id: string) => id ? win.querySelector<HTMLButtonElement>(`[role=radio][title="${id}"]`) : win.querySelector<HTMLButtonElement>('[data-start-card=new]') ?? undefined;
    expect(radio('s-mine')?.disabled).toBe(true);
    if (pick !== undefined) {
      click(radio(pick));
      expect(radio(pick)?.getAttribute('aria-checked')).toBe('true');
    }
    await act(async () => { await vi.advanceTimersByTimeAsync(1500); });
    click(byText(expected ? 'Continue' : 'Start', win));
    await flush();
    expect(onStart).toHaveBeenCalledTimes(1);
    expect(onStart.mock.calls[0]?.[5].session).toBe(expected);
  });
});

// The round 5 live-hub check (agent-28): a pane draws the confirm twice for its agent, in its head card (t-4359) and in the agent view, and
// the head card is gone once the agent is closed. Restart… from either must still open the start window: the plan read before the stop
// cannot live only in the confirm that showed, which unmounts with the head card at the very moment the agent is seen closed.
describe('Restart…: the confirm that sent the stop is gone when the agent closes', () => {
  it('still opens the start window with the plan', async () => {
    const plan: RestartPlan = { node: 'n1', path: '/w/shop', kind: 'shell', settings: [] };
    const restart = { plan: async () => plan, open: vi.fn() };
    const close = async () => undefined;
    // `head`: the head card's confirm, drawn first (so it is the one that shows); the head card draws nothing for a closed agent.
    const draw = (a: AgentTileModel) => act(() => root.render(<CloseAgentContext.Provider value={close}><RestartAgentContext.Provider value={restart}>
      {!a.closed && <div data-head=""><CloseConfirm agent={a} where="pane" /></div>}
      <div data-view=""><CloseConfirm agent={a} where="pane" /></div>
    </RestartAgentContext.Provider></CloseAgentContext.Provider>));
    draw(agent({ kind: 'shell' }));
    act(() => closeAsk.ask('n1/a-1', 'pane', true));
    expect(document.querySelectorAll('[role=alertdialog]')).toHaveLength(1);
    click(byText(t('restart-go')));
    await flush();
    expect(confirmBox()?.textContent).toContain(t('restart-waiting'));
    draw(agent({ kind: 'shell', closed: true }));
    await flush();
    expect(restart.open).toHaveBeenCalledWith(plan);
    expect(closeAsk.get()).toBeUndefined();
  });
});
