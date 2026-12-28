// @vitest-environment jsdom
// t-4359 (R4-3, the round 3 close audit's gap 3): an agent pane's head is one card. Its views are named buttons (Terminal or Conversation,
// Files, Changes) and Restart and Stop are buttons at its end, not only rows of ⋯. The head is the pane's, not the agent view's, so it
// stays while the pane shows the agent's files or changes, and Stop asks there too.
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
const actions = (close: boolean) => Object.freeze({ openAgent: noop, openFromHome: noop, openTool: noop, review: noop, history: noop, browse: noop, showNeeds: noop, showChanges: noop,
  dismiss: noop, answers: {} as AnswerGuard, chat: {}, ...(close ? { closeAgent: async () => undefined } : {}), loadDiff: async () => undefined }) as unknown as HostActions;
const terminalFor = (): TerminalSource => ({ connect: () => ({ sendInput() {}, resize() {}, close() {} }) });
const restart = { plan: async () => undefined, open: noop };
const draw = (panel: string, close = true) => {
  const ws = workspaceOf({ version: LAYOUT_VERSION, root: { type: 'pane', id: 'p1', panel, bind: { agent: a.id } } });
  act(() => root.render(<RestartAgentContext.Provider value={restart}><div style={{ position: 'relative', width: 1000, height: 700 }}>
    <Workspace ws={ws} dispatch={(_x: Action) => {}} fleet={[a]} bindings={{ attention: new Map() }} narrow={false} panels={BUILTIN_REGISTRY} state={state}
      sources={{ loadDiff: async () => undefined, filesOf: () => undefined } as never} actions={actions(close)} terminalFor={terminalFor} welcome={<p />} />
  </div></RestartAgentContext.Provider>));
};
const head = () => host.querySelector<HTMLElement>('[data-pane="p1"] [data-pane-head]');
const views = () => [...(head()?.querySelectorAll<HTMLButtonElement>('[data-pane-view]') ?? [])];

describe('an agent pane\'s head card (t-4359)', () => {
  it('names its views and has Restart and Stop as buttons', () => {
    draw('agent');
    expect(head()).not.toBeNull();
    expect(views().map((v) => v.textContent?.trim())).toEqual([t('focus-terminal'), t('chat-log'), t('console-files'), t('ide-tab-changes'), t('agent-tasks')]);
    expect(views()[0]?.getAttribute('aria-pressed')).toBe('true');
    expect(head()?.querySelector('[data-pane-restart]')?.textContent?.trim()).toBe(t('pane-restart'));
    expect(head()?.querySelector('[data-pane-stop]')?.textContent?.trim()).toBe(t('pane-stop'));
    // The views are the head's now, not the strip's.
    expect(host.querySelector('.pane-bar [data-pane-views]')).toBeNull();
  });

  it('stays while the pane shows the agent\'s files, and Stop asks there', () => {
    draw('files');
    expect(views().find((v) => v.getAttribute('aria-pressed') === 'true')?.dataset.paneView).toBe('files');
    act(() => { head()?.querySelector<HTMLButtonElement>('[data-pane-stop]')?.click(); });
    expect(document.querySelector('[data-close-confirm]')?.textContent).toContain(t('close-title', { name: 'claude · sky' }));
  });

  it.each(['restart', 'stop'])('returns to %s even when a click does not focus the button', async (action) => {
    draw('agent');
    const button = head()!.querySelector<HTMLButtonElement>(`[data-pane-${action}]`)!;
    expect(button.closest('[data-pane]')?.getAttribute('tabindex')).toBe('-1');
    act(() => { button.click(); });
    act(() => { document.querySelector<HTMLButtonElement>('[data-close-keep]')!.click(); });
    await vi.waitFor(() => expect(document.activeElement === button).toBe(true));
  });

  it('offers neither Restart nor Stop to someone who may not close the agent', () => {
    draw('agent', false);
    expect(head()).not.toBeNull();
    expect(head()?.querySelector('[data-pane-restart], [data-pane-stop]')).toBeNull();
  });
});

// t-4420 (R5-3, the round 4 close audit's gap 4): the head card names the agent (its avatar, its name, "machine · project" and its state),
// so the info row under it no longer says those, and the agent's screen is framed under it.
describe("an agent pane's head card names the agent (t-4420)", () => {
  it('shows the avatar, the name, the machine and project, and the state', () => {
    draw('agent');
    const who = head()?.querySelector<HTMLElement>('[data-pane-who]');
    expect(who?.querySelector('.kit-avatar')).not.toBeNull();
    expect(who?.querySelector('[data-pane-who-name]')?.textContent).toBe('claude · sky');
    expect(who?.querySelector('[data-pane-who-machine]')?.textContent).toBe('Laptop');
    expect(who?.querySelector('[data-pane-who-folder]')?.textContent).toBe('webshop');
    expect(who?.querySelector('[data-pane-who-state]')?.textContent).toContain(t('state-working'));
  });

  it('names it on its files too, and for someone who may not close it', () => {
    draw('files', false);
    expect(head()?.querySelector('[data-pane-who-name]')?.textContent).toBe('claude · sky');
  });

  it('leaves the state, the machine and the project out of the info row under it', () => {
    draw('agent');
    const info = host.querySelector<HTMLElement>('[data-pane="p1"] [data-agent-info]');
    expect(info).not.toBeNull();
    expect(info?.querySelector('[data-agent-state]')).toBeNull();
    expect(info?.querySelector('[data-crumb="machine"]')).toBeNull();
    expect(info?.textContent).not.toContain('webshop');
  });

  it('has the agent\'s plan limits in the head of every view that shows the agent itself, not in the row under it (t-15766)', () => {
    const limits = `button[aria-label="${t('usage-limits-title')}"]`;
    for (const view of ['agent', 'conversation'] as const) {
      draw(view);
      expect(head()?.querySelectorAll(limits), view).toHaveLength(1);
      // Its twin for a narrow pane is there too; the pane's width shows one of the two (panes.css; scripts/e2e-explorer-no-bars.mjs).
      expect(host.querySelectorAll(`[data-agent-info] ${limits}:not(.agent-info__limits)`), view).toHaveLength(0);
    }
    draw('files');
    expect(head()?.querySelector(limits)).toBeNull();
  });

  it("frames the agent's screen under the card", () => {
    draw('agent');
    expect(host.querySelector('[data-pane="p1"] [data-agent-screen]')).not.toBeNull();
  });
});


describe("a frame with one agent pane folds its bar into the card (t-4420, slice B)", () => {
  it('draws no bar; the card is where the pane is dragged from, with ⋯ and its tools', () => {
    draw('agent');
    expect(host.querySelector('.pane-bar')).toBeNull();
    const card = head() as HTMLElement;
    expect(card.hasAttribute('data-bar-folded')).toBe(true);
    const grip = card.querySelector<HTMLElement>('[data-pane-label]') as HTMLElement;
    expect(grip.hasAttribute('data-pane-who')).toBe(true);
    expect(grip.title).toBe('claude · sky');
    expect(card.querySelector('[data-pane-tools] [aria-haspopup=menu]')).not.toBeNull();
  });

  it('keeps the bar over a frame of tabs, and the card under it unfolded', () => {
    const ws = workspaceOf({ version: LAYOUT_VERSION, root: { type: 'tabs', active: 0, children: [
      { type: 'pane', id: 'p1', panel: 'agent', bind: { agent: a.id } }, { type: 'pane', id: 'p2', panel: 'files', bind: { agent: a.id } }] } });
    act(() => root.render(<RestartAgentContext.Provider value={restart}><div style={{ position: 'relative', width: 1000, height: 700 }}>
      <Workspace ws={ws} dispatch={(_x: Action) => {}} fleet={[a]} bindings={{ attention: new Map() }} narrow={false} panels={BUILTIN_REGISTRY} state={state}
        sources={{ loadDiff: async () => undefined, filesOf: () => undefined } as never} actions={actions(true)} terminalFor={terminalFor} welcome={<p />} />
    </div></RestartAgentContext.Provider>));
    expect(host.querySelector('.pane-bar [role=tablist]')).not.toBeNull();
    expect(host.querySelector('[data-bar-folded]')).toBeNull();
  });
});
