// @vitest-environment jsdom
// t-11614 slice 2 (M6, the maintainer's yes 2026-12-20): the phone draws no chat bar above a conversation. The top bar says every agent's
// state, a chat agent's too (before, t-5434 left it to that bar); a context nearly full is said after it; usage is the top bar's own
// button; and History opens from the agent's ⋯ menu.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel, SessionModel } from '../model';
import { PhoneAgent } from './Phone';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
vi.mock('../terminal/TerminalView', () => ({ TerminalView: () => null }));

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const agent: AgentTileModel = { id: 'n1/a1', name: 'fake · amber', accent: '', machine: 'laptop', machineId: 'n1', workspace: 'w', state: 'idle', preview: '' };
const machines = [{ id: 'n1', name: 'laptop', os: 'linux', online: true, agentsRunning: 1, lastSeenMs: 0 }];
const session = (contextTokens: number): SessionModel => ({ modes: [], models: [], currentMode: '', currentModel: '', contextTokens, contextWindow: 100_000 });
const draw = (a: AgentTileModel) => act(() => root.render(<PhoneAgent agent={a} agents={[a]} machines={machines} approvals={[]} onOpen={() => undefined} onBack={() => undefined} />));
const subtitle = () => host.querySelector('.agent-phone-status') ?? null;
const titleState = (a: AgentTileModel) => { draw(a); return host.querySelector('.phone__top [data-state-words]')?.textContent ?? null; };
const actions = () => host.querySelector<HTMLButtonElement>('button[aria-label="Actions for fake · amber"]');

describe('the phone top bar above a conversation (M6)', () => {
  it('says the state of every agent, a live chat agent\'s too', () => {
    expect(titleState({ ...agent, terminal: false })).toContain('Idle');
    expect(titleState(agent)).toContain('Idle');
    expect(titleState({ ...agent, terminal: false, closed: true })).not.toBeNull();
  });

  it('names the open group for the conversation or terminal', () => {
    draw({ ...agent, terminal: false });
    expect(host.querySelector('.phone-pane[role="group"]')?.getAttribute('aria-label')).toBe('Conversation');
    draw({ ...agent, terminal: true });
    expect(host.querySelector('.phone-pane[role="group"]')?.getAttribute('aria-label')).toBe('Terminal');
  });

  it('draws no chat bar above the log', () => {
    draw({ ...agent, terminal: false });
    expect(host.querySelector('[role=log]')).not.toBeNull();
    expect(host.querySelector('[data-chat-header]')).toBeNull();
  });

  it('says a context nearly full after the state, where the meter turns, and nothing below it', () => {
    draw({ ...agent, terminal: false, session: session(85_000) });
    expect(subtitle()?.querySelector('[data-context-high]')?.textContent).toBe('85% context');
    draw({ ...agent, terminal: false, session: session(79_000) });
    expect(subtitle()?.querySelector('[data-context-high]')).toBeNull();
    draw({ ...agent, terminal: false, session: session(80_000) });
    expect(subtitle()?.querySelector('[data-context-high]')?.textContent).toBe('80% context');
  });

  it('opens History from the agent\'s ⋯ menu', () => {
    draw({ ...agent, terminal: false });
    act(() => actions()?.click());
    const history = [...document.querySelectorAll<HTMLElement>('[role=menuitem]')].find((e) => e.textContent === 'History');
    expect(history).toBeDefined();
    act(() => history?.click());
    expect(document.querySelector('[role=dialog]')?.textContent).toContain('History');
  });

  it('offers no History in ⋯ for a terminal agent shown as its terminal', () => {
    draw(agent);
    act(() => actions()?.click());
    expect([...document.querySelectorAll('[role=menuitem]')].some((e) => e.textContent === 'History')).toBe(false);
  });
});
