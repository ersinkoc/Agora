// @vitest-environment jsdom
// t-4403 (the maintainer): the typing grant leaves the pane's head. A grant for this one agent is a slim line at the bottom of its pane,
// under the terminal where the person types; a grant for its whole project or machine is not drawn in the pane at all (the window's
// status bar shows it once, `TypingGrantsStatus`), and nothing about typing is in the pane's strip or head card.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import type { AnswerGuard } from '../components/useAnswerGuard';
import type { TerminalSource } from '../terminal/source';
import type { ListedGrant } from '../terminal/typingGrant';
import { TypingGrantsContext } from '../terminal/typingOk';
import { BUILTIN_REGISTRY, type HostActions } from './builtinPanels';
import { workspaceOf, type Action } from './engine';
import type { PanelState } from './panels';
import { LAYOUT_VERSION } from './tree';
import { Workspace } from './Workspace';

vi.mock('../terminal/TerminalView', () => ({ TerminalView: () => null }));
(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
(globalThis as { ResizeObserver?: unknown }).ResizeObserver = class { observe() {} unobserve() {} disconnect() {} };

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); localStorage.clear(); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); document.body.replaceChildren(); localStorage.clear(); });

const a: AgentTileModel = {
  id: 'laptop/agent-3', name: 'claude · sky', kind: 'claude', hostKind: 'claude', accent: 'var(--agent-sky)', state: 'working', machine: 'Laptop', machineId: 'laptop',
  workspace: '/w/webshop', project: 'webshop', projectId: 'id:webshop', preview: '', terminal: true, worktree: { path: '/w/webshop' },
} as AgentTileModel;
const noop = () => {};
const state: PanelState = Object.freeze({ fleet: [a], machines: [], approvals: [], attention: [], changed: [], messages: [], boards: [], projects: [], now: 0, link: 'live' as const });
const actions = Object.freeze({ openAgent: noop, openFromHome: noop, openTool: noop, review: noop, history: noop, browse: noop, showNeeds: noop, showChanges: noop,
  dismiss: noop, answers: {} as AnswerGuard, chat: {}, loadDiff: async () => undefined }) as unknown as HostActions;
const terminalFor = (): TerminalSource => ({ connect: () => ({ sendInput() {}, resize() {}, close() {} }) });
const flush = async () => { await act(async () => { for (let i = 0; i < 6; i++) await Promise.resolve(); }); };
const draw = async (list: ListedGrant[]) => {
  const ws = workspaceOf({ version: LAYOUT_VERSION, root: { type: 'pane', id: 'p1', panel: 'agent', bind: { agent: a.id } } });
  act(() => root.render(<TypingGrantsContext.Provider value={{ list: async () => list, end: async () => undefined }}>
    <div style={{ position: 'relative', width: 1000, height: 700 }}>
      <Workspace ws={ws} dispatch={(_x: Action) => {}} fleet={[a]} bindings={{ attention: new Map() }} narrow={false} panels={BUILTIN_REGISTRY} state={state}
        sources={{ loadDiff: async () => undefined, filesOf: () => undefined } as never} actions={actions} terminalFor={terminalFor} welcome={<p />} />
    </div></TypingGrantsContext.Provider>));
  await flush();
};
const body = () => host.querySelector<HTMLElement>('[data-pane="p1"]');
const later = Date.now() + 60 * 60_000;

describe('where an agent pane shows its typing grant (t-4403)', () => {
  it('a grant for this agent is a line at the bottom of its pane, under the terminal, and not in its strip or head', async () => {
    await draw([{ grantId: 'g1', scope: 'agent:agent-3', commands: ['terminal.input'], expiresAtMs: later }]);
    const line = body()?.querySelector<HTMLElement>('[data-pane-typing]');
    expect(line?.querySelector('[data-typing-grant]')?.textContent).toContain('You can type · 1 h 0 min');
    // The pane's last part: after its head and its terminal.
    expect(body()?.lastElementChild).toBe(line);
    expect(host.querySelector('.pane-bar [data-typing-grant], [data-pane-head] [data-typing-grant]')).toBeNull();
  });

  it('a grant for the agent\'s whole project or machine is not drawn in the pane: the status bar shows it once', async () => {
    await draw([
      { grantId: 'g2', scope: 'project:id:webshop', commands: ['terminal.input'], expiresAtMs: later },
      { grantId: 'g3', scope: 'node', commands: ['terminal.input'], expiresAtMs: later },
    ]);
    expect(host.querySelector('[data-typing-grant]')).toBeNull();
  });
});
