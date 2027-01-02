// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { languageReady, setLanguage, t } from '../i18n';
import type { AgentTileModel } from '../model';
import type { ChatLine, ChatSource } from '../net/chat';
import { ChatActionsContext, type ChatActions } from './chatActions';
import { PromptBox, STOP_FEEDBACK_MS } from './PromptBox';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); vi.useRealTimers(); });

const line = (id: number, over: Partial<ChatLine> = {}): ChatLine => ({ id, atMs: id * 1000, role: 'agent', kind: 'text', text: `entry ${id}`, path: '', ...over });
const prompt = (id: number, queued = false) => line(id, { role: 'user', queued });
const tool = (id: number, status: ChatLine['status'] = 'completed') => line(id, { kind: 'tool', text: '{"tool":"Read","arguments":{"file_path":"a.rs"}}', callId: `c${id}`, status });
const a: AgentTileModel = { id: 'n/a', name: 'codex', accent: 'var(--agent-teal)', machine: 'm', workspace: '/w', state: 'working', preview: '', terminal: false };
function mount(lines: ChatLine[], actions: ChatActions = {}, agent = a) {
  let push!: (lines: ChatLine[], replace?: boolean) => void;
  const source: ChatSource = { connect(on) { push = (lines, replace = false) => on(lines, replace); on(lines, true); return { close() {} }; } };
  const render = (next: AgentTileModel) => act(() => root.render(<ChatActionsContext.Provider value={actions}><PromptBox agent={next} source={source} send={async () => true} /></ChatActionsContext.Provider>));
  render(agent);
  return { render, push: (more: ChatLine[]) => act(() => push(more)), replace: (next: ChatLine[]) => act(() => push(next, true)) };
}
const stop = () => host.querySelector<HTMLButtonElement>('[data-stop-turn]')!;
const status = () => host.querySelector('[data-turn-stop-status]')?.textContent;

describe('waiting belongs to its turn', () => {
  const history = () => [prompt(1), tool(2), line(3), prompt(4), line(5), prompt(6), line(7), prompt(8), line(9), prompt(10), line(11, { kind: 'permission', outcome: 'pending', approvalId: 'p' })];
  it('does not mark an old read when four later prompts lead to a permission request, including a fresh window', () => {
    mount(history(), {}, { ...a, state: 'needs-you' });
    expect(host.querySelectorAll('[data-steps]')).toHaveLength(1);
    expect(host.querySelector('[data-steps]')?.getAttribute('data-flag')).toBeNull();
    expect(host.querySelector('[data-steps]')?.textContent).not.toContain('Waiting for you');
    expect(host.querySelector('[data-permission]')).toBeTruthy();
  });
  it('moves the agent state from the previous read to only the new turn, while a queued prompt still belongs after it', () => {
    const view = mount([prompt(1), tool(2)], {}, { ...a, state: 'needs-you' });
    expect(host.querySelector('[data-steps]')?.getAttribute('data-flag')).toBe('needs-you');
    view.push([prompt(3), tool(4), prompt(5, true)]);
    expect([...host.querySelectorAll('[data-steps]')].map(e => e.getAttribute('data-flag'))).toEqual([null, 'needs-you']);
  });
  it('keeps failed calls visible without reviving an old unanswered permission', () => {
    mount([prompt(1), tool(2, 'failed'), line(3, { kind: 'permission', outcome: 'pending', approvalId: 'old' }), prompt(4), line(5)], {}, { ...a, state: 'needs-you' });
    expect(host.querySelector('[data-steps]')?.getAttribute('data-flag')).toBe('call-failed');
  });
  it('keeps the failed exit flag on the last turn', () => {
    mount([prompt(1), tool(2)], {}, { ...a, state: 'finished', closed: true, exitCode: 1 });
    expect(host.querySelector('[data-steps]')?.getAttribute('data-flag')).toBe('failed');
  });
});

describe('a stop belongs to its turn', () => {
  it('says Stopping immediately, keeps focus and ignores duplicate presses until the answer', async () => {
    let finish!: (ok: boolean) => void;
    const cancelTurn = vi.fn(() => new Promise<boolean>(resolve => { finish = resolve; }));
    const view = mount([prompt(1), tool(2, 'in_progress')], { cancelTurn });
    const button = stop(); button.focus();
    act(() => button.click());
    expect(status()).toBe('Stopping…');
    expect(button.getAttribute('aria-label')).toContain('Stop turn');
    expect(document.activeElement).toBe(button);
    expect(button.getAttribute('aria-disabled')).toBe('true');
    act(() => button.click());
    expect(cancelTurn).toHaveBeenCalledTimes(1);
    await act(async () => finish(true));
    expect(status()).toBe('Stopping…');
    act(() => button.click());
    expect(cancelTurn).toHaveBeenCalledTimes(1);
    view.render({ ...a, state: 'idle' });
    expect(status()).toBe('');
  });
  it('lets an acknowledged stop be retried after the bound if no turn end arrives, without saying it failed', async () => {
    vi.useFakeTimers();
    const cancelTurn = vi.fn(async () => true);
    mount([prompt(1), tool(2)], { cancelTurn });
    await act(async () => stop().click());
    act(() => vi.advanceTimersByTime(STOP_FEEDBACK_MS - 1));
    expect(status()).toBe('Stopping…');
    expect(stop().getAttribute('aria-disabled')).toBe('true');
    act(() => vi.advanceTimersByTime(1));
    expect(status()).toBe('');
    expect(stop().hasAttribute('aria-disabled')).toBe(false);
    await act(async () => stop().click());
    expect(cancelTurn).toHaveBeenCalledTimes(2);
  });
  it('clears an accepted stop timer before another agent uses the box', async () => {
    vi.useFakeTimers();
    const view = mount([prompt(1), tool(2)], { cancelTurn: async () => true });
    await act(async () => stop().click());
    act(() => vi.advanceTimersByTime(STOP_FEEDBACK_MS / 2));
    view.render({ ...a, id: 'n/b' });
    expect(status()).toBe('');
    await act(async () => stop().click());
    act(() => vi.advanceTimersByTime(STOP_FEEDBACK_MS / 2));
    expect(status()).toBe('Stopping…');
  });
  it('can drop two queued prompts after Stop is accepted, without sending duplicate plain stops', async () => {
    let finish!: (ok: boolean) => void;
    const cancelTurn = vi.fn(() => new Promise<boolean>(resolve => { finish = resolve; }));
    mount([prompt(1), tool(2), prompt(3, true), prompt(4, true)], { cancelTurn });
    act(() => stop().click());
    const button = (text: string) => [...host.querySelectorAll<HTMLButtonElement>('button')].find(b => b.textContent === text)!;
    act(() => button('Drop the queue').click());
    expect(button('Drop and stop the turn').disabled).toBe(true);
    await act(async () => finish(true));
    expect(status()).toBe('Stopping…');
    act(() => stop().click());
    expect(cancelTurn).toHaveBeenCalledTimes(1);
    // The accepted plain stop closes any old question; the person can now ask to drop what still waits.
    act(() => button('Drop the queue').click());
    expect(button('Drop and stop the turn').disabled).toBe(false);
    act(() => button('Drop and stop the turn').click());
    expect(cancelTurn.mock.calls).toEqual([['n/a', false], ['n/a', true]]);
    expect(status()).toBe('Stopping…');
    expect(button('Drop and stop the turn').disabled).toBe(true);
    await act(async () => finish(true));
    expect(status()).toBe('Stopping…');
  });
  it.each(['idle', 'finished'] as const)('clears a failed stop once the agent becomes %s and keeps it cleared on a later turn', async state => {
    const view = mount([prompt(1), tool(2)], { cancelTurn: async () => false });
    await act(async () => stop().click());
    expect(status()).toBe('The turn did not stop.');
    view.render({ ...a, state });
    expect(status()).toBe('');
    view.push([prompt(3), tool(4)]);
    view.render(a);
    expect(status()).toBe('');
  });
  it('clears the failure when another sent prompt begins without an intermediate idle event', async () => {
    const view = mount([prompt(1), tool(2)], { cancelTurn: async () => false });
    await act(async () => stop().click());
    expect(status()).toBe('The turn did not stop.');
    view.push([prompt(3, true)]);
    expect(status()).toBe('The turn did not stop.');
    view.push([prompt(3)]);
    expect(status()).toBe('');
  });
  it.each(['false', 'throw'] as const)('ignores a late %s from a stop whose turn ended', async answer => {
    let finish!: () => void;
    const cancelTurn = vi.fn(() => new Promise<boolean>((resolve, reject) => { finish = () => answer === 'throw' ? reject(new Error('late')) : resolve(false); }));
    const view = mount([prompt(1), tool(2)], { cancelTurn });
    act(() => stop().click());
    expect(status()).toBe('Stopping…');
    view.render({ ...a, state: 'idle' });
    expect(status()).toBe('');
    view.push([prompt(3), tool(4)]);
    view.render(a);
    await act(async () => finish());
    expect(status()).toBe('');
    act(() => stop().click());
    expect(cancelTurn).toHaveBeenCalledTimes(2);
    await act(async () => finish());
    expect(status()).toBe('The turn did not stop.');
  });
  it('clears a pending stop when the next prompt arrives while Working remains unchanged', async () => {
    let finish!: (ok: boolean) => void;
    const view = mount([prompt(1), tool(2)], { cancelTurn: () => new Promise<boolean>(resolve => { finish = resolve; }) });
    act(() => stop().click());
    view.push([prompt(3), tool(4)]);
    expect(status()).toBe('');
    await act(async () => finish(false));
    expect(status()).toBe('');
  });
  it('does not clear a current stop because older history arrives', async () => {
    let finish!: (ok: boolean) => void;
    const view = mount([prompt(10), tool(11)], { cancelTurn: () => new Promise<boolean>(resolve => { finish = resolve; }) });
    act(() => stop().click());
    view.replace([prompt(1), tool(2), prompt(10), tool(11)]);
    expect(status()).toBe('Stopping…');
    await act(async () => finish(false));
    expect(status()).toBe('The turn did not stop.');
  });
  it('has a Turkish pending label', async () => {
    setLanguage('tr');
    await languageReady();
    expect(t('turn-stopping')).toBe('Tur durduruluyor…');
  });
});
