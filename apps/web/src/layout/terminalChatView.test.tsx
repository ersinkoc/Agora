// @vitest-environment jsdom
// ADR-0168 (t-5520 S3): a terminal agent whose machine reads its session file has a Chat view beside its Terminal, in the pane head's
// views; the conversation panel then draws its conversation with a composer, and says the agent's state once (its session bar). An agent
// the window offers no Chat view for keeps its views, and the conversation panel says it has none.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { AgentTileModel } from '../model';
import type { AnswerGuard } from '../components/useAnswerGuard';
import { RestartAgentContext } from '../components/CloseAgent';
import { closeAsk } from '../net/closeAgent';
import type { TerminalSource } from '../terminal/source';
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
afterEach(() => { act(() => { closeAsk.cancel(); root.unmount(); }); document.body.replaceChildren(); localStorage.clear(); vi.restoreAllMocks(); });

const a: AgentTileModel = {
  id: 'laptop/agent-3', name: 'claude · sky', kind: 'claude', hostKind: 'claude', accent: 'var(--agent-sky)', state: 'working', machine: 'Laptop', machineId: 'laptop',
  workspace: '/w/webshop', project: 'webshop', projectId: 'id:webshop', preview: '', terminal: true, worktree: { path: '/w/webshop' },
} as AgentTileModel;
const noop = () => {};
const state: PanelState = Object.freeze({ fleet: [a], machines: [], approvals: [], attention: [], changed: [], messages: [], boards: [], projects: [], now: 0, link: 'live' as const });
const actions = (close: boolean, transcript = true) => Object.freeze({ sendPrompt: async () => true, ...(transcript ? { transcript: (x: AgentTileModel) => x.id === a.id } : {}), openAgent: noop, openFromHome: noop, openTool: noop, review: noop, history: noop, browse: noop, showNeeds: noop, showChanges: noop,
  dismiss: noop, answers: {} as AnswerGuard, chat: {}, ...(close ? { closeAgent: async () => undefined } : {}), loadDiff: async () => undefined }) as unknown as HostActions;
const terminalFor = (): TerminalSource => ({ connect: () => ({ sendInput() {}, resize() {}, close() {} }) });
const restart = { plan: async () => undefined, open: noop };
const chat = { connect: () => ({ close() {} }) };
const draw = (panel: string, transcript = true, close = true) => {
  const ws = workspaceOf({ version: LAYOUT_VERSION, root: { type: 'pane', id: 'p1', panel, bind: { agent: a.id } } });
  act(() => root.render(<RestartAgentContext.Provider value={restart}><div style={{ position: 'relative', width: 1000, height: 700 }}>
    <Workspace ws={ws} dispatch={(_x: Action) => {}} fleet={[a]} bindings={{ attention: new Map() }} narrow={false} panels={BUILTIN_REGISTRY} state={state}
      sources={{ loadDiff: async () => undefined, filesOf: () => undefined, chatOf: () => chat } as never} actions={actions(close, transcript)} terminalFor={terminalFor} welcome={<p />} />
  </div></RestartAgentContext.Provider>));
};
const head = () => host.querySelector<HTMLElement>('[data-pane="p1"] [data-pane-head]');
const views = () => [...(head()?.querySelectorAll<HTMLButtonElement>('[data-pane-view]') ?? [])];

describe('a terminal agent\'s Chat view (ADR-0168)', () => {
  it('is a view beside its Terminal where the window offers it', () => {
    draw('agent');
    expect(views().map((v) => v.textContent?.trim())).toEqual([t('focus-terminal'), t('chat-log'), t('console-files'), t('ide-tab-changes')]);
    expect(views()[1]?.dataset.paneView).toBe('conversation');
  });

  it('draws the conversation with a composer and says the state once, in its session bar', () => {
    draw('conversation');
    expect(views().find((v) => v.getAttribute('aria-pressed') === 'true')?.dataset.paneView).toBe('conversation');
    const screen = host.querySelector('[data-pane="p1"] [data-agent-screen]');
    expect(screen?.querySelector('textarea')).not.toBeNull();
    expect(screen?.textContent).not.toContain(t('layout-no-conversation'));
    expect(head()?.querySelector('[data-pane-who-state]')).toBeNull();
  });

  it('is not offered otherwise, and the conversation panel says there is none', () => {
    draw('agent', false);
    expect(views().map((v) => v.dataset.paneView)).toEqual(['agent', 'files', 'changes']);
    draw('conversation', false);
    expect(host.querySelector('[data-pane="p1"]')?.textContent).toContain(t('layout-no-conversation'));
    expect(host.querySelector('[data-pane="p1"] textarea')).toBeNull();
  });
});
