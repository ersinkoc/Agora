// @vitest-environment jsdom
// ADR-0161 on the phone: an agent's one-line activity shows on its row in the list and on its own page as the window shows it: only
// while it runs and works (the view sets `activity` only then) and only while it holds no claimed board task.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import type { ApprovalModel, BoardModel } from '../net/view';
import { QuotaProvider } from '../components/Quota';
import { PhoneAgent, PhoneHome } from './Phone';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
vi.mock('../terminal/TerminalView', () => ({ TerminalView: () => null }));

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const working: AgentTileModel = {
  id: 'n1/a1', name: 'claude · amber', accent: '', machine: 'laptop', machineId: 'n1', workspace: 'w', project: 'login-fix', projectId: 'p1',
  state: 'working', preview: '', activity: { kind: 'edit', path: 'src/auth.rs', tool: '', step: '', cut: false, sinceMs: 1 },
};
const machines = [{ id: 'n1', name: 'laptop', os: 'linux', online: true, agentsRunning: 1, lastSeenMs: 0 }];
const board = (ownerId: string): BoardModel =>
  ({ projectId: 'p1', tasks: [{ id: 't-1', title: 'Fix the login', status: 'claimed', ownerId }] }) as unknown as BoardModel;
const doing = () => [...host.querySelectorAll('[data-phone-doing]')].map((el) => el.textContent);

const home = (agent: AgentTileModel, boards?: BoardModel[]) =>
  act(() => root.render(<PhoneHome agents={[agent]} machines={machines} approvals={[]} link="live" onOpen={() => undefined} boards={boards} />));
const page = (agent: AgentTileModel, boards?: BoardModel[], approvals: ApprovalModel[] = []) =>
  act(() => root.render(<PhoneAgent agent={agent} agents={[agent]} machines={machines} approvals={approvals} onOpen={() => undefined} onBack={() => undefined} boards={boards} />));

describe('the phone says what a working agent is doing (ADR-0161)', () => {
  it('on its row and its page, in the window words, while it holds no claimed task', () => {
    home(working);
    expect(doing()).toEqual(['Editing src/auth.rs']);
    page(working, [board('n1/other')]);
    expect(doing()).toEqual(['Editing src/auth.rs']);
  });

  it('not while it holds a claimed task, by its full id or its local one', () => {
    for (const owner of ['n1/a1', 'a1']) {
      home(working, [board(owner)]);
      expect(doing()).toEqual([]);
      page(working, [board(owner)]);
      expect(doing()).toEqual([]);
    }
  });

  it('keeps the row over a coding agent\'s terminal before, during and after a turn, and never over a shell, a conversation or an ended agent', () => {
    const { activity: _, ...gap } = working;
    const kept = () => host.querySelector('.agent-phone-status')?.hasAttribute('data-keeps-row');
    for (const agent of [{ ...gap, state: 'idle' as const }, working, gap, { ...gap, state: 'needs-you' as const }, { ...gap, state: 'idle' as const }]) {
      page({ ...agent, kind: 'claude-code' });
      expect(kept()).toBe(true);
    }
    for (const kind of ['shell', undefined, '']) {
      page({ ...gap, ...(kind === undefined ? {} : { kind }) });
      expect(kept()).toBe(false);
    }
    page({ ...working, kind: 'claude-code', terminal: false });
    expect(kept()).toBe(false);
    page({ ...gap, kind: 'claude-code', closed: true });
    expect(kept()).toBe(false);
  });

  it('shows the whole activity over the terminal by a tap, and closes it by a second one or Escape', () => {
    const path = `src/${'a-long-folder-name/'.repeat(6)}auth.rs`;
    page({ ...working, kind: 'claude-code', activity: { ...working.activity!, path } });
    expect(doing()[0]).not.toContain(path);
    const tap = () => act(() => host.querySelector<HTMLElement>('[data-phone-activity-open]')!.click());
    const whole = () => document.querySelector('[data-phone-activity-whole]');
    expect(whole()).toBeNull();
    tap();
    expect(whole()?.textContent).toBe(`Editing ${path}`);
    tap();
    expect(whole()).toBeNull();
    tap();
    act(() => { document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })); });
    expect(whole()).toBeNull();
    // A request that comes while they are open closes them, and none opens over its answers; after it they do not come back by themselves.
    const at = { ...working, kind: 'claude-code', activity: { ...working.activity!, path } };
    const ask = { id: 'm1/a1/1', node: 'm1', localId: '1', agentId: at.id, agentName: at.name, machineName: 'm1', action: 'Edit', detail: '', expiresAtMs: 0, requestedAtMs: 1 } as ApprovalModel;
    tap();
    expect(whole()).not.toBeNull();
    page(at, undefined, [ask]);
    expect(whole()).toBeNull();
    expect(host.querySelector('[data-phone-activity-open]')).toBeNull();
    page(at);
    expect(whole()).toBeNull();
    // A conversation wraps the words as before and needs no tap.
    page({ ...working, kind: 'claude-code', terminal: false });
    expect(host.querySelector('[data-phone-activity-open]')).toBeNull();
  });

  it('reserves the activity slot between updates during a turn, never for idle or ended agents', () => {
    const { activity: _, ...gap } = working;
    const slot = () => host.querySelector('.agent-phone-status .phone-activity');
    page(gap);
    expect(slot()?.firstElementChild?.getAttribute('aria-hidden')).toBe('true');
    expect(doing()).toEqual([]);
    page(working);
    expect(slot()?.querySelector('[data-phone-doing]')?.hasAttribute('aria-hidden')).toBe(false);
    expect(doing()).toEqual(['Editing src/auth.rs']);
    page({ ...working, activity: { ...working.activity!, kind: 'run', path: '' } });
    expect(doing()).toEqual(['Running a command']);
    page(gap);
    expect(slot()?.textContent).toBe('Editing src/auth.rs');
    expect(doing()).toEqual([]);
    page({ ...gap, id: 'n1/a2' });
    expect(slot()?.textContent).toBe('Running a command');
    page({ ...gap, state: 'needs-you' });
    expect(slot()?.firstElementChild?.getAttribute('aria-hidden')).toBe('true');
    for (const agent of [{ ...gap, state: 'idle' as const }, { ...gap, closed: true }]) {
      page(agent);
      expect(slot()).toBeNull();
    }
  });

  it('not without a line (the view keeps one only while it runs and works), nor for a closed agent', () => {
    const { activity: _, ...idle } = working;
    home({ ...idle, state: 'idle' });
    expect(doing()).toEqual([]);
    page({ ...working, closed: true });
    expect(doing()).toEqual([]);
  });
});

it('shows a live session warning in the phone list and header until the agent switches back', () => {
  const session = { modes: [{ id: 'free', name: 'Free', description: '', skipsPermissions: true }], models: [], currentModel: '', contextTokens: 0, contextWindow: 0 };
  for (const draw of [home, page]) {
    for (const currentMode of ['free', 'ask']) {
      draw({ ...working, session: { ...session, currentMode } });
      const signs = host.querySelectorAll('[data-no-ask]');
      expect(signs).toHaveLength(currentMode === 'free' ? 1 : 0);
      if (currentMode === 'free') expect(signs[0]?.getAttribute('data-no-ask')).toBe('session');
    }
  }
});

it('keeps new or expiring plan times out of the row above a pending request, but in More', () => {
  const agent = { ...working, kind: 'codex', terminal: false };
  const ask = { id: 'n1/a1/1', node: 'n1', localId: '1', agentId: agent.id, agentName: agent.name,
    machineName: 'n1', action: 'Edit', detail: '', expiresAtMs: 0, requestedAtMs: 1 } as ApprovalModel;
  const now = Date.UTC(2026, 11, 30, 12);
  const reading = { tool: 'codex', machineId: 'n1', window: 'five_hour', usedPercent: 97, observedAtMs: now, resetsAtMs: now + 80 * 60_000 };
  const show = (pending: number, percent = 0, expired = false) => act(() => root.render(
    <QuotaProvider obs={percent ? [{ ...reading, usedPercent: percent, resetsAtMs: expired ? now : reading.resetsAtMs }] : []} machines={new Map()} fixedNow={now}>
      <PhoneAgent agent={agent} agents={[agent]} machines={machines} approvals={[ask, { ...ask, id: 'n1/a1/2', localId: '2' }].slice(0, pending)} onOpen={() => undefined} onBack={() => undefined} />
    </QuotaProvider>,
  ));
  const line = () => host.querySelector('.agent-phone-status .agent-reset');
  show(2);
  expect(line()).toBeNull();
  show(2, 70);
  expect(line()).toBeNull();
  show(1, 97);
  expect(line()).toBeNull();
  act(() => host.querySelector<HTMLButtonElement>('.phone__top button[aria-label^="Actions for"]')!.click());
  expect(document.querySelector('[data-label="Reset timeline"]')?.textContent).toContain('97%');
  act(() => { document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })); });
  show(1, 97, true);
  expect(line()).toBeNull();
  show(0, 97);
  expect(line()?.textContent).toContain('97% · 1 h 20 min');
});

it('keeps a permanent location row before the phone receives the branch', () => {
  page(working);
  const where = () => host.querySelector<HTMLElement>('.phone__top [data-pane-who-where]');
  const row = where();
  expect(row?.textContent).toContain('login-fix');
  expect(row?.textContent).toContain('laptop');
  expect(row?.querySelector('[data-pane-who-branch]')).toBeNull();
  for (const branch of ['main', 'feature/long-branch-name-ending', '']) {
    page({ ...working, branch });
    expect(where()).toBe(row);
    expect(row?.querySelector('[data-pane-who-branch]')?.textContent).toBe(branch || undefined);
    expect(row?.title).toBe(['login-fix', 'laptop', branch].filter(Boolean).join(' · '));
  }
});
