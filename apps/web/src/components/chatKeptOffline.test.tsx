// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import type { ChatLine, ChatSource } from '../net/chat';
import { PromptBox } from './PromptBox';

// t-5500 (round 10, finding 1): moving between places remounts an agent's conversation. While the hub is away its source delivers
// nothing (the window cannot subscribe), so a fresh mount said "Nothing said yet" under a list that says "This view is from 9:47 PM".
// The window keeps the last conversation each source gave it, and the next live delivery replaces it as before.

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const agent: AgentTileModel = { id: 'n1/a-1', machineId: 'n1', name: 'one', accent: '#fff', machine: 'm', workspace: '/w', state: 'idle', preview: '', terminal: false };
const line = (id: number, text: string): ChatLine => ({ id, atMs: id, role: 'agent', kind: 'text', text, path: '' });
const flush = () => act(async () => { await Promise.resolve(); await Promise.resolve(); });

/** A source whose window goes offline and back: while `live` it delivers what `deliver` holds, offline it delivers nothing. */
function sourceOf() {
  const state = { live: true, deliver: [line(1, 'hello world'), line(2, 'counted')], listeners: new Set<(l: ChatLine[], r: boolean) => void>() };
  const source: ChatSource = {
    connect(on) {
      state.listeners.add(on);
      if (state.live) on(state.deliver, true);
      return { close() { state.listeners.delete(on); } };
    },
  };
  return { source, state };
}

const mount = async (source: ChatSource) => { act(() => root.render(<PromptBox agent={agent} source={source} send={async () => true} />)); await flush(); };
const unmount = () => act(() => root.render(<div />));

describe('an agent\'s conversation while the hub is away', () => {
  it('keeps the last conversation when the pane is drawn again offline', async () => {
    const { source, state } = sourceOf();
    await mount(source);
    expect(host.textContent).toContain('counted');
    unmount();
    state.live = false;
    await mount(source);
    expect(host.textContent).toContain('hello world');
    expect(host.textContent).toContain('counted');
    expect(host.textContent).not.toContain('Nothing said yet');
    // Nor the empty conversation's invitation (t-11614 F12).
    expect(host.querySelector('[data-chat-empty]')).toBeNull();
  });

  it('takes what the agent says once live again, in place of the kept lines', async () => {
    const { source, state } = sourceOf();
    await mount(source);
    unmount();
    state.live = false;
    await mount(source);
    act(() => { for (const on of state.listeners) on([line(1, 'hello world'), line(2, 'counted'), line(3, 'done since')], true); });
    await flush();
    expect(host.textContent).toContain('done since');
    act(() => { for (const on of state.listeners) on([line(9, 'a fresh start')], true); });
    await flush();
    expect(host.textContent).toContain('a fresh start');
    expect(host.textContent).not.toContain('counted');
  });

  it('keeps nothing across sources: another agent starts empty', async () => {
    const first = sourceOf();
    await mount(first.source);
    unmount();
    const other = sourceOf();
    other.state.live = false;
    await mount(other.source);
    expect(host.textContent).not.toContain('counted');
    // The empty conversation (t-11614 F12: the agent's avatar and "Tell {name} what to do").
    expect(host.querySelector('[data-chat-empty]')).not.toBeNull();
  });
});
