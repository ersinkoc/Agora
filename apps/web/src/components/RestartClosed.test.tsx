// @vitest-environment jsdom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { AgentTileModel } from '../model';
import { RestartAgentContext } from './CloseAgent';
import { RestartClosed } from './RestartClosed';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

it.each([true, false])('confirms the exact saved options before starting, new conversation %s', async fresh => {
  setLanguage('en');
  const host = document.createElement('div');
  document.body.append(host);
  const root = createRoot(host);
  const agent: AgentTileModel = { id: 'm/a', name: 'Parser', accent: '#fff', machineId: 'm', machine: 'Laptop',
    closed: true, workspace: '/a', state: 'idle', terminal: true, preview: '' };
  const plan = { agentId: 'a', runId: 'abc', path: '/a', projectId: 'p', kind: 'probe', accountId: 'none',
    settings: [{id: 'effort', value: 'high'}], launchOptions: ['skip'], skipsPermissions: true, sessionId: 'last' };
  const closed = { available: () => true, inspect: vi.fn(async () => plan), start: vi.fn(async () => {}) };
  try {
    act(() => root.render(<RestartAgentContext.Provider value={{ closed, plan: vi.fn(), open: vi.fn() }}>
      <RestartClosed agent={agent} />
    </RestartAgentContext.Provider>));
    await act(async () => host.querySelector('button')!.click());
    expect(closed.inspect).toHaveBeenCalledWith('m', 'a');
    expect(closed.start).not.toHaveBeenCalled();
    expect(document.body.textContent).toContain(t('restart-skip'));
    expect(document.body.textContent).toContain('high');
    const label = t(fresh ? 'start-session-new' : 'restart-last');
    await act(async () => Array.from(document.querySelectorAll('button')).find(b => b.textContent === label)!.click());
    expect(closed.start).toHaveBeenCalledWith('m', plan, fresh);
  } finally { act(() => root.unmount()); host.remove(); }
});

it.each([true, false])('only offers a replacement for the inspected revision, matching %s', async matching => {
  setLanguage('en');
  const host = document.createElement('div');
  document.body.append(host);
  const root = createRoot(host);
  const agent: AgentTileModel = { id: 'm/a', name: 'Parser', accent: '#fff', machineId: 'm', machine: 'Laptop',
    closed: true, workspace: '/a', state: 'idle', terminal: true, preview: '' };
  const plan = { agentId: 'a', runId: 'abc', path: '/a', projectId: 'p', kind: 'probe', accountId: 'none',
    settings: [], launchOptions: [], skipsPermissions: false, sessionId: 'last', promptRevision: 'old' };
  const closed = { available: () => true, inspect: vi.fn(async () => plan), start: vi.fn(async () => {}) };
  const prompts = { available: () => true, read: vi.fn(async () => ({
    name: 'review', text: 'Old instructions', revision: matching ? 'old' : 'different',
    replacementRevision: 'next', replacementText: 'New instructions',
  })), upgrade: vi.fn(async () => {}) };
  try {
    act(() => root.render(<RestartAgentContext.Provider value={{ closed, prompts, plan: vi.fn(), open: vi.fn() }}>
      <RestartClosed agent={agent} />
    </RestartAgentContext.Provider>));
    expect(prompts.read).not.toHaveBeenCalled();
    await act(async () => host.querySelector('button')!.click());
    const upgrade = Array.from(document.querySelectorAll('button')).find(b => b.textContent === t('prompt-upgrade'));
    expect(!!upgrade).toBe(matching);
    expect(prompts.upgrade).not.toHaveBeenCalled();
    if (upgrade) {
      expect(document.body.textContent).toContain('Old instructions');
      expect(document.body.textContent).toContain('New instructions');
      await act(async () => upgrade.click());
      expect(prompts.upgrade).toHaveBeenCalledWith('m', plan, 'next');
    }
    expect(closed.start).not.toHaveBeenCalled();
  } finally { act(() => root.unmount()); host.remove(); }
});

it('drops stale inspect results and rejections from an earlier open (F516910)', async () => {
  setLanguage('en');
  const host = document.createElement('div');
  document.body.append(host);
  const root = createRoot(host);
  const agent: AgentTileModel = { id: 'm/a', name: 'Parser', accent: '#fff', machineId: 'm', machine: 'Laptop',
    closed: true, workspace: '/a', state: 'idle', terminal: true, preview: '' };
  const plan = { agentId: 'a', runId: 'abc', path: '/a', projectId: 'p', kind: 'probe', accountId: 'none',
    settings: [], launchOptions: [], skipsPermissions: false, sessionId: 'last' };
  let rejectFirst!: (reason?: unknown) => void;
  let resolveSecond!: (value: typeof plan) => void;
  let call = 0;
  const closed = {
    available: () => true,
    inspect: vi.fn(() => (++call === 1
      ? new Promise<typeof plan>((_res, rej) => { rejectFirst = rej; })
      : new Promise<typeof plan>((res) => { resolveSecond = res; }))),
    start: vi.fn(async () => {}),
  };
  try {
    act(() => root.render(<RestartAgentContext.Provider value={{ closed, plan: vi.fn(), open: vi.fn() }}>
      <RestartClosed agent={agent} />
    </RestartAgentContext.Provider>));
    await act(async () => host.querySelector('button')!.click());
    const cancel = Array.from(document.querySelectorAll('button')).find(b => b.textContent === t('start-cancel'))!;
    await act(async () => cancel.click());
    await act(async () => host.querySelector('button')!.click());
    await act(async () => { resolveSecond(plan); });
    await act(async () => { rejectFirst(new Error('stale')); });
    expect(document.body.querySelector('[role="alert"]')).toBeNull();
    expect(Array.from(document.querySelectorAll('button')).find(b => b.textContent === t('restart-last'))).toBeDefined();
  } finally { act(() => root.unmount()); host.remove(); }
});

it('ignores a second confirm click while closed.start is in flight', async () => {
  setLanguage('en');
  const agent: AgentTileModel = { id: 'm/a', name: 'Parser', accent: '#fff', machineId: 'm', machine: 'Laptop',
    closed: true, workspace: '/a', state: 'idle', terminal: true, preview: '' };
  const plan = { agentId: 'a', runId: 'abc', path: '/a', projectId: 'p', kind: 'probe', accountId: 'none',
    settings: [], launchOptions: [], skipsPermissions: false, sessionId: 'last' };
  let resolveStart!: () => void;
  const start = vi.fn(() => new Promise<void>((r) => { resolveStart = r; }));
  const inspect = vi.fn(async () => plan);
  const host = document.createElement('div');
  document.body.appendChild(host);
  const root = createRoot(host);
  try {
    await act(async () => root.render(
      <RestartAgentContext.Provider value={{ closed: { available: () => true, inspect, start }, plan: vi.fn(), open: vi.fn() }}>
        <RestartClosed agent={agent} />
      </RestartAgentContext.Provider>,
    ));
    await act(async () => host.querySelector('button')!.click());
    await act(async () => {});
    const primary = document.body.querySelector<HTMLButtonElement>('[role="dialog"] button.button--primary')!;
    await act(async () => {
      primary.click();
      primary.click();
    });
    expect(start).toHaveBeenCalledTimes(1);
    await act(async () => { resolveStart(); });
  } finally { act(() => root.unmount()); host.remove(); }
});

it('resets dialog and busy state when agent.id changes while start is in flight (F517005)', async () => {
  setLanguage('en');
  const mkAgent = (id: string): AgentTileModel => ({
    id, name: id, accent: '#fff', machineId: 'm', machine: 'Laptop',
    closed: true, workspace: '/a', state: 'idle', terminal: true, preview: '',
  });
  const mkPlan = (agentId: string) => ({
    agentId, runId: 'abc', path: '/a', projectId: 'p', kind: 'probe', accountId: 'none',
    settings: [], launchOptions: [], skipsPermissions: false, sessionId: 'last',
  });
  let rejectStale!: (e: unknown) => void;
  const staleStart = vi.fn(() => new Promise<void>((_, rej) => { rejectStale = rej; }));
  const freshStart = vi.fn(async () => {});
  const closed = {
    available: () => true,
    inspect: vi.fn(async (_node: string, id: string) => mkPlan(id)),
    start: vi.fn((_node: string, plan: { agentId: string }) => (plan.agentId === 'a' ? staleStart() : freshStart())),
  };
  const host = document.createElement('div');
  document.body.append(host);
  const root = createRoot(host);
  try {
    const renderAgent = (id: string) => act(() => root.render(
      <RestartAgentContext.Provider value={{ closed, plan: vi.fn(), open: vi.fn() }}>
        <RestartClosed agent={mkAgent(id)} />
      </RestartAgentContext.Provider>,
    ));
    renderAgent('m/a');
    await act(async () => host.querySelector('button')!.click());
    const startBtnA = Array.from(document.querySelectorAll('button')).find(b => b.textContent === t('start-session-new'))!;
    await act(async () => { startBtnA.click(); });
    expect(startBtnA.disabled).toBe(true);

    renderAgent('m/b');
    expect(document.querySelector('[role="dialog"]')).toBeNull();

    await act(async () => host.querySelector('button')!.click());
    const startBtnB = Array.from(document.querySelectorAll('button')).find(b => b.textContent === t('start-session-new'))!;
    expect(startBtnB.disabled).toBe(false);

    await act(async () => { rejectStale(new Error('stale')); });
    expect(document.querySelector('[role="alert"]')).toBeNull();
  } finally { act(() => root.unmount()); host.remove(); }
});

it('resets open/busy and ignores stale start when availability drops and recovers (F517025)', async () => {
  const mkAgent = (id: string) => ({
    id, name: id, machine: 'm', machineId: 'm', state: 'idle', closed: true, interrupted: false,
  }) as unknown as AgentTileModel;
  const mkPlan = (agentId: string) => ({
    agentId, runId: 'abc', path: '/a', projectId: 'p', kind: 'probe', accountId: 'none',
    settings: [], launchOptions: [], skipsPermissions: false, sessionId: 'last',
  });
  let rejectStale!: (e: unknown) => void;
  const staleStart = vi.fn(() => new Promise<void>((_, rej) => { rejectStale = rej; }));
  const onClosed = { available: () => true, inspect: vi.fn(async (_n: string, id: string) => mkPlan(id)), start: staleStart };
  const offClosed = { ...onClosed, available: () => false };
  const host = document.createElement('div');
  document.body.append(host);
  const root = createRoot(host);
  try {
    const render = (closed: typeof onClosed) => act(() => root.render(
      <RestartAgentContext.Provider value={{ closed, plan: vi.fn(), open: vi.fn() }}>
        <RestartClosed agent={mkAgent('m/a')} />
      </RestartAgentContext.Provider>,
    ));
    render(onClosed);
    await act(async () => host.querySelector('button')!.click());
    const startBtn = () => Array.from(document.querySelectorAll('button')).find(b => b.textContent === t('start-session-new'))!;
    await act(async () => { startBtn().click(); });
    expect(startBtn().disabled).toBe(true);

    render(offClosed);
    render(onClosed);
    expect(document.querySelector('[role="dialog"]')).toBeNull();

    await act(async () => { rejectStale(new Error('stale')); });
    expect(document.querySelector('[role="alert"]')).toBeNull();
  } finally { act(() => root.unmount()); host.remove(); }
});

it.each([
  ['protocol.invalid_message', 'agent.restart', true],
  ['protocol.invalid_message', 'other', false],
  ['node.offline', 'agent.restart', false],
] as const)('explains a missing local record only for a refused restart plan (%s, %s)', async (code, field, explain) => {
  setLanguage('en');
  const host = document.createElement('div');
  document.body.append(host);
  const root = createRoot(host);
  const agent: AgentTileModel = { id: 'm/a', name: 'Parser', accent: '#fff', machineId: 'm', machine: 'Laptop',
    closed: true, workspace: '/a', state: 'finished', terminal: false, preview: '' };
  const closed = { available: () => true, inspect: vi.fn(async () => { throw { code, params: { field } }; }), start: vi.fn(async () => {}) };
  try {
    act(() => root.render(<RestartAgentContext.Provider value={{ closed, plan: vi.fn(), open: vi.fn() }}>
      <RestartClosed agent={agent} />
    </RestartAgentContext.Provider>));
    await act(async () => host.querySelector('button')!.click());
    const words = document.querySelector('[role="alert"]')?.textContent;
    if (explain) {
      expect(words).toContain('It could not be started again.');
      expect(words).toContain('If this machine no longer has');
      expect(words).toContain('Start a new agent');
    } else expect(words).toBe(t('restart-unavailable'));
    expect(closed.start).not.toHaveBeenCalled();
  } finally { act(() => root.unmount()); host.remove(); }
});
