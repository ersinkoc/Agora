// @vitest-environment jsdom
// t-11614 slice 2 (M6, the maintainer's yes 2026-12-20): the phone draws no chat bar above a conversation. The top bar says every agent's
// state, a chat agent's too (before, t-5434 left it to that bar); a context nearly full is said after it; usage is the top bar's own
// button; and History opens from the agent's ⋯ menu.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel, SessionModel } from '../model';
import type { ChatLine, ChatSource } from '../net/chat';
import type { ApprovalModel } from '../net/view';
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

  // t-18318: Search stands beside Next, and moves down to the tools where the letters leave the name no room, live with the text size.
  it('moves Search to the tools by the width in the window\'s own letters', async () => {
    const real = window.matchMedia;
    window.matchMedia = ((media: string) => {
      const below = /^\(width < ([\d.]+)(px|rem)\)$/.exec(media);
      return { media, matches: !!below && 390 < Number(below[1]) * (below[2] === 'rem' ? 16 : 1), addEventListener() {}, removeEventListener() {} };
    }) as unknown as typeof window.matchMedia;
    const waits: AgentTileModel = { ...agent, id: 'n1/a2', name: 'fake · blue', state: 'needs-you' };
    const inBar = () => [...host.querySelectorAll('[data-phone-find]')].map((e) => !!e.closest('.phone__top'));
    const letters = (px: string) => act(async () => { document.documentElement.style.fontSize = px; await Promise.resolve(); });
    try {
      await letters('16px');
      act(() => root.render(<PhoneAgent agent={{ ...agent, terminal: false }} agents={[agent, waits]} machines={machines} approvals={[]}
        onOpen={() => undefined} onBack={() => undefined} />));
      expect(host.querySelector('.phone-next')).not.toBeNull();
      expect(inBar()).toEqual([true]);
      await letters('24px');
      expect(inBar()).toEqual([false]);
      await letters('16px');
      expect(inBar()).toEqual([true]);
    } finally { window.matchMedia = real; document.documentElement.style.fontSize = ''; }
  });

  // t-19125: a request on the screen says what it asks itself; its record in the conversation says it again only once it stands alone.
  describe('a request that waits', () => {
    const ask = (id: string): ApprovalModel => ({ id: `n1/${id}`, node: 'n1', localId: id, agentId: 'n1/a1', agentName: 'amber', action: 'Write', detail: JSON.stringify({ path: `${id}.rs`, content: 'x' }), expiresAtMs: 9e12 });
    const record = (id: number, over: Partial<ChatLine>): ChatLine => ({ id, atMs: id, role: 'agent', kind: 'permission', text: `asks-${id}`, path: '', ...over });
    const lines = [record(1, { approvalId: 'gone', outcome: 'pending' }), record(2, { approvalId: 'never' }), record(3, { outcome: 'pending' }), record(4, { approvalId: 'r1', outcome: 'pending' })];
    const source: ChatSource = { connect(on) { on(lines, true); return { close() {} }; } };
    const show = (approvals: ApprovalModel[]) => act(() => root.render(<PhoneAgent agent={{ ...agent, terminal: false, state: 'needs-you' }} agents={[]} machines={machines}
      approvals={approvals} onResolve={() => undefined} chatSource={source} sendPrompt={async () => true} onOpen={() => undefined} onBack={() => undefined} />));
    const said = () => lines.filter((l) => host.querySelector('[role=log]')?.textContent?.includes(l.text)).map((l) => l.id);

    it('leaves what it asks out of its own record alone, and only while it is listed', () => {
      show([ask('r1')]);
      expect(host.querySelectorAll('[data-permission=pending]').length).toBe(4);
      expect(said()).toEqual([1, 2, 3]);
      show([]);
      expect(said()).toEqual([1, 2, 3, 4]);
    });

    it('hands the keyboard from a card that was answered to the next request, in the bar', async () => {
      show([ask('r1'), ask('r2'), ask('r3')]);
      act(() => host.querySelector<HTMLButtonElement>('.phone-dock__btn')?.click());
      const answer = [...host.querySelectorAll<HTMLButtonElement>('.phone-asks button')].find((b) => b.textContent === 'Deny');
      act(() => answer?.focus());
      expect(document.activeElement).toBe(answer);
      show([ask('r2'), ask('r3')]);
      await act(async () => { await Promise.resolve(); });
      expect(host.querySelector('.phone-dock')?.textContent).toContain('Needs you · 2');
      expect(document.activeElement).toBe(host.querySelector('.phone-dock'));
    });
  });

  // t-17828: an ended chat agent's summary took the place of its conversation, and of the words in the box.
  describe('an ended chat agent', () => {
    const said: ChatSource = { connect(on) { on([{ id: 1, atMs: 1, role: 'agent', kind: 'text', text: 'the last answer', path: '' }], true); return { close() {} }; } };
    const show = (over: Partial<AgentTileModel>, source: ChatSource | undefined = said) => act(() => root.render(<PhoneAgent agent={{ ...agent, terminal: false, ...over }} agents={[]} machines={machines}
      approvals={[]} chatSource={source} sendPrompt={async () => true} onOpen={() => undefined} onBack={() => undefined} />));
    const read = () => host.querySelector<HTMLButtonElement>('[data-ended-conversation]');
    const back = () => act(() => host.querySelector<HTMLButtonElement>('.phone__top button')?.click());
    const box = () => host.querySelector('textarea');
    const type = (v: string) => act(() => { Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')?.set?.call(box(), v); box()?.dispatchEvent(new Event('input', { bubbles: true })); });

    it('has its conversation one press from its summary, with History, and Back to the summary', () => {
      show({ closed: true });
      expect(host.textContent).not.toContain('the last answer');
      expect(read()?.textContent).toBe('Conversation');
      act(() => read()?.click());
      expect(host.querySelector('[role=log]')?.textContent).toContain('the last answer');
      expect(host.querySelector('[data-phone-find]')).not.toBeNull();
      act(() => actions()?.click());
      expect([...document.querySelectorAll('[role=menuitem]')].some((e) => e.textContent === 'History')).toBe(true);
      back();
      expect(host.querySelector('[role=log]')).toBeNull();
      expect(read()).not.toBeNull();
    });

    it('leaves the words being typed on the screen when it ends, to read', () => {
      const source: ChatSource = { ...said };
      show({}, source);
      type('half a thought');
      show({ closed: true }, source);
      expect(box()?.value).toBe('half a thought');
      expect(box()?.readOnly).toBe(true);
      back();
      expect(box()).toBeNull();
      act(() => read()?.click());
      expect(box()?.value).toBe('half a thought');
    });

    it('negative control: with nothing typed its summary shows, as before, and a terminal agent has no such button', () => {
      const source: ChatSource = { ...said };
      show({}, source);
      show({ closed: true }, source);
      expect(host.querySelector('[role=log]')).toBeNull();
      expect(read()).not.toBeNull();
      show({ closed: true, terminal: true }, source);
      expect(read()).toBeNull();
    });
  });

  it('offers no History in ⋯ for a terminal agent shown as its terminal', () => {
    draw(agent);
    act(() => actions()?.click());
    expect([...document.querySelectorAll('[role=menuitem]')].some((e) => e.textContent === 'History')).toBe(false);
  });
});
