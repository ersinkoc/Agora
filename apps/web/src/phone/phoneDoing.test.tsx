// @vitest-environment jsdom
// ADR-0161 on the phone: an agent's one-line activity shows on its row in the list and on its own page as the window shows it: only
// while it runs and works (the view sets `activity` only then) and only while it holds no claimed board task.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import type { BoardModel } from '../net/view';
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
const page = (agent: AgentTileModel, boards?: BoardModel[]) =>
  act(() => root.render(<PhoneAgent agent={agent} agents={[agent]} machines={machines} approvals={[]} onOpen={() => undefined} onBack={() => undefined} boards={boards} />));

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
