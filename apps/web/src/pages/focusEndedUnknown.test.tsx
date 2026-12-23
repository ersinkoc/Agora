// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import type { ChatLine, ChatSource } from '../net/chat';
import { Focus } from '../screens';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

// t-13780 (agent-305): the page chooses for an ended agent the window cannot tell once; the list of kinds arriving later (which turns
// the tile into a terminal or a chat) does not swap what is shown, until another agent is opened.
const base: AgentTileModel = { id: 'n1/a', name: 'mystery · amber', accent: '#fff', machine: 'm', workspace: '/w', state: 'finished', preview: '', closed: true };
const unknown = { ...base, terminal: true, surfaceUnknown: true as const, terminalEnded: true as const };
const entry = { id: 1, role: 'agent', text: 'kept words' } as unknown as ChatLine;
const chat: ChatSource = { connect(fn) { queueMicrotask(() => fn([entry], true)); return { close() {} }; } };
const terminal = { connect: () => ({ sendInput: vi.fn(), resize: vi.fn(), close: vi.fn() }) };

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });
const draw = (a: AgentTileModel) => act(() => root.render(<Focus agent={a} onBack={() => {}} source={terminal} chatSource={chat} />));

describe('an ended agent the window cannot tell, on its page', () => {
  it('keeps the conversation it showed when the kinds arrive and say terminal', async () => {
    draw(unknown);
    await act(async () => { await Promise.resolve(); });
    expect(host.textContent).toContain('kept words');
    draw({ ...base, terminal: true, terminalEnded: true }); // the kinds arrived: a terminal kind
    expect(host.textContent).toContain('kept words');
    expect(host.querySelector('[data-terminal-history]')).toBeNull();
  });

  it('keeps it too when the kinds say chat, and lets another agent choose afresh', async () => {
    draw(unknown);
    await act(async () => { await Promise.resolve(); });
    draw({ ...base, terminal: false });
    expect(host.textContent).toContain('kept words');
    expect(host.textContent).not.toContain('Tell it what to do');
    draw({ ...base, id: 'n1/b', terminal: true, terminalEnded: true });
    expect(host.querySelector('[data-terminal-history]')).not.toBeNull();
  });

  it('lets go once the agent runs again: ended again with its terminal seen, it shows its own screen', async () => {
    draw(unknown);
    await act(async () => { await Promise.resolve(); });
    expect(host.textContent).toContain('kept words');
    draw({ ...base, closed: false, state: 'working', terminal: true }); // resumed, its terminal seen
    draw({ ...base, terminal: true }); // ended again; this page saw its terminal
    expect(host.querySelector('[data-ended-unknown]')).toBeNull();
    expect(host.textContent).not.toContain('kept words');
    expect(host.querySelector('[data-terminal-history]')).toBeNull();
  });
});

describe('the page of an ended agent the window cannot tell (t-13964)', () => {
  it('is named after the agent, not called a terminal, and promises no live terminal', async () => {
    act(() => root.render(<Focus agent={unknown} onBack={() => {}} chatSource={chat} />));
    await act(async () => { await Promise.resolve(); });
    const pane = host.querySelector('[role=group]');
    expect(pane?.getAttribute('aria-label')).toBe('mystery · amber');
    expect(host.textContent).not.toContain('The live terminal appears here');
  });
});
