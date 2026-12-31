// @vitest-environment jsdom
// A plugin's prepared prompt in a chat agent's box (ADR-0114 Amendment B, B5): it lands only in an empty box, is marked with the plugin's
// name until sent or cleared, and is never sent by itself: Send and Enter wait for the person to put the keyboard in the box and for the
// dwell; to an agent that acts without asking, the first Send asks once more.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import { ATTENTION_DWELL_MS } from '../net/attention';
import { drafts } from '../plugins/drafts';
import { PromptBox } from './PromptBox';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
(globalThis as { ResizeObserver?: unknown }).ResizeObserver = class { observe() {} unobserve() {} disconnect() {} };

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
// The window's one draft store outlives a test: a draft a failing test left waiting must not land in the next one.
afterEach(() => { act(() => root.unmount()); host.remove(); for (const id of ['n/chat', 'n/other']) drafts.take(id); });

const agent = (over: Partial<AgentTileModel> = {}): AgentTileModel => ({ id: 'n/chat', name: 'chat', accent: '#fff', machine: 'm', workspace: '/w', state: 'idle', preview: '', terminal: false, ...over });
const box = () => host.querySelector('textarea') as HTMLTextAreaElement;
const sendButton = () => host.querySelector('button[type=submit]') as HTMLButtonElement;
const wait = (ms: number) => act(async () => { await new Promise((r) => setTimeout(r, ms)); });
const enter = () => act(() => { box().dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true })); });
const typeInto = (v: string) => act(() => {
  const set = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')?.set;
  set?.call(box(), v);
  box().dispatchEvent(new Event('input', { bubbles: true }));
});

function draw(a: AgentTileModel) {
  const sent: string[] = [];
  act(() => root.render(<PromptBox agent={a} send={async (_a, body) => { sent.push(body); return true; }} />));
  return sent;
}

describe('a prepared prompt', () => {
  it('in a box reused for another agent (not remounted), the first agent\'s text and plugin mark go and the second\'s draft lands', () => {
    const send = async () => true;
    act(() => root.render(<PromptBox agent={agent()} send={send} />));
    act(() => drafts.put('n/chat', 'For the first agent', { name: 'First', dev: false }));
    expect(box().value).toBe('For the first agent');
    act(() => drafts.put('n/other', 'For the second agent', { name: 'Second', dev: false }));
    act(() => root.render(<PromptBox agent={agent({ id: 'n/other', name: 'other' })} send={send} />));
    expect(box().value).toBe('For the second agent');
    const line = host.querySelector('[data-plugin-draft]') as HTMLElement;
    expect(line.textContent).toContain('Second');
    expect(line.textContent).not.toContain('First');
    expect(sendButton().disabled).toBe(true);
  });

  it('waiting before its box is drawn (the pane was just brought forward), it lands when the box mounts and stays', () => {
    act(() => drafts.put('n/chat', 'Prepared before the box', { name: 'P', dev: false }));
    draw(agent());
    expect(box().value).toBe('Prepared before the box');
    expect(host.querySelector('[data-plugin-draft]')).not.toBeNull();
  });

  it('lands in an empty box, marked, and goes only after the person puts the keyboard in the box and the dwell', async () => {
    const sent = draw(agent());
    act(() => drafts.put('n/chat', 'Please run the tests', { name: 'Test helper', dev: false }));
    expect(box().value).toBe('Please run the tests');
    const line = host.querySelector('[data-plugin-draft]') as HTMLElement;
    expect(line.textContent).toContain('Test helper');
    expect(line.textContent).toContain('wrote this. Read it before you send it.');
    expect(line.querySelector('[data-plugin-mark]')).not.toBeNull();
    expect(document.activeElement).not.toBe(box());
    // Not by itself: Send is off, and Enter on its way does nothing.
    expect(sendButton().disabled).toBe(true);
    await enter();
    expect(sent).toEqual([]);
    // The person comes to the box; the dwell still runs.
    act(() => { box().focus(); });
    expect(sendButton().disabled).toBe(true);
    await wait(ATTENTION_DWELL_MS + 50);
    expect(sendButton().disabled).toBe(false);
    await act(async () => { sendButton().click(); await Promise.resolve(); });
    expect(sent).toEqual(['Please run the tests']);
    await wait(10);
    expect(host.querySelector('[data-plugin-draft]')).toBeNull();
  });

  it('never touches the person\'s draft: a box with text makes the agent busy and takes nothing', () => {
    draw(agent());
    typeInto('my own words');
    expect(drafts.holdsText('n/chat')).toBe(true);
    act(() => root.render(<></>));
    expect(drafts.holdsText('n/chat')).toBe(false);
  });

  it('Clear empties the box and takes the line away', async () => {
    draw(agent());
    act(() => drafts.put('n/chat', 'Something', { name: 'P', dev: true }));
    expect(host.querySelector('[data-plugin-draft] [data-plugin-mark]')?.textContent).toContain('development');
    act(() => (host.querySelector('[data-plugin-draft-clear]') as HTMLButtonElement).click());
    await wait(10);
    expect(box().value).toBe('');
    expect(host.querySelector('[data-plugin-draft]')).toBeNull();
  });

  it('to an agent that acts without asking, says so and asks once more before the first Send', async () => {
    const sent = draw(agent({ skipsPermissions: true }));
    act(() => drafts.put('n/chat', 'Delete the build folder', { name: 'P', dev: false }));
    const line = host.querySelector('[data-plugin-draft]') as HTMLElement;
    expect(line.hasAttribute('data-risky')).toBe(true);
    expect(line.textContent).toContain('acts without asking');
    act(() => { box().focus(); });
    await wait(ATTENTION_DWELL_MS + 50);
    await act(async () => { sendButton().click(); await Promise.resolve(); });
    expect(sent).toEqual([]);
    const ask = host.querySelector('[data-plugin-draft-ask]') as HTMLElement;
    expect(ask.getAttribute('role')).toBe('alertdialog');
    expect(ask.textContent).toContain('Send text a plugin wrote to an agent that acts without asking?');
    // A click that lands on the question's Send within the dwell (a double click meant for Send) answers nothing.
    const yes = ask.querySelector('[data-plugin-draft-yes]') as HTMLButtonElement;
    expect(yes.disabled).toBe(true);
    await act(async () => { yes.click(); await Promise.resolve(); });
    expect(sent).toEqual([]);
    await wait(ATTENTION_DWELL_MS + 50);
    expect(yes.disabled).toBe(false);
    await act(async () => { yes.click(); await Promise.resolve(); });
    expect(sent).toEqual(['Delete the build folder']);
  });

  it('a text longer than the box shows goes only once the person scrolled it to its end, and says how many lines it is', async () => {
    const sent = draw(agent());
    // The box shows 100 px of a 1,000 px text.
    let top = 0;
    Object.defineProperty(box(), 'scrollHeight', { configurable: true, get: () => 1000 });
    Object.defineProperty(box(), 'clientHeight', { configurable: true, get: () => 100 });
    Object.defineProperty(box(), 'scrollTop', { configurable: true, get: () => top, set: (v: number) => { top = v; } });
    const text = ['Looks harmless.', ...Array.from({ length: 40 }, () => ''), 'Then something else.'].join('\n');
    act(() => drafts.put('n/chat', text, { name: 'P', dev: false }));
    expect(host.querySelector('[data-plugin-draft-more]')?.textContent).toContain('42 lines');
    act(() => { box().focus(); });
    await wait(ATTENTION_DWELL_MS + 50);
    expect(sendButton().disabled).toBe(true);
    await enter();
    expect(sent).toEqual([]);
    act(() => { top = 900; box().dispatchEvent(new Event('scroll')); });
    expect(host.querySelector('[data-plugin-draft-more]')).toBeNull();
    expect(sendButton().disabled).toBe(false);
  });

  // A box with the sizes of a drawn one: `cap` is the most the window lets it show, `text` the height its text wraps to.
  function sized(of: { cap: number; text: number }) {
    const own = () => Math.min(of.cap, Math.max(40, parseFloat(box().style.height) || 0));
    Object.defineProperty(box(), 'clientHeight', { configurable: true, get: () => own() });
    Object.defineProperty(box(), 'scrollHeight', { configurable: true, get: () => Math.max(own(), of.text) });
  }
  function observed() {
    const all = new Set<() => void>(), before = globalThis.ResizeObserver;
    globalThis.ResizeObserver = class { run: () => void; constructor(run: () => void) { this.run = run; } observe() { all.add(this.run); } unobserve() {} disconnect() { all.delete(this.run); } } as never;
    return { resize: () => act(() => { for (const run of [...all]) run(); }), restore: () => { globalThis.ResizeObserver = before; } };
  }
  const more = () => host.querySelector('[data-plugin-draft-more]');

  it('a text the box grows to show whole asks for no scrolling from its first drawing', () => {
    draw(agent());
    sized({ cap: 200, text: 90 });
    act(() => drafts.put('n/chat', 'One line that wraps to a few rows', { name: 'P', dev: false }));
    expect(box().style.height).toBe('90px');
    expect(more()).toBeNull();
  });

  it.each([['wider', { cap: 100, text: 60 }, 500], ['higher', { cap: 300, text: 150 }, 0]])('a box made %s until the whole text shows asks for no scrolling any more', async (_, then, width) => {
    const watch = observed();
    try {
      draw(agent());
      const of = { cap: 100, text: 150 };
      sized(of);
      act(() => drafts.put('n/chat', 'A text that wraps', { name: 'P', dev: false }));
      act(() => { box().focus(); });
      await wait(ATTENTION_DWELL_MS + 50);
      expect(more()).not.toBeNull();
      // Still too long for it: nothing is let go.
      of.text = 140;
      watch.resize();
      expect(more()).not.toBeNull();
      expect(sendButton().disabled).toBe(true);
      // Not drawn at all (its pane is hidden): nobody read anything.
      Object.assign(of, { cap: 0, text: 0 });
      watch.resize();
      expect(more()).not.toBeNull();
      Object.assign(of, then);
      Object.defineProperty(box(), 'clientWidth', { configurable: true, get: () => width });
      watch.resize();
      expect(more()).toBeNull();
      expect(sendButton().disabled).toBe(false);
    } finally { watch.restore(); }
  });

  it('is not taken by a box of another agent, a viewer\'s window or an ended agent', () => {
    act(() => root.render(<PromptBox agent={agent({ id: 'n/other' })} send={async () => true} />));
    act(() => drafts.put('n/chat', 'for chat', { name: 'P', dev: false }));
    expect(box().value).toBe('');
    expect(drafts.take('n/chat')?.text).toBe('for chat');
    act(() => root.render(<PromptBox agent={agent()} />));
    act(() => drafts.put('n/chat', 'viewer', { name: 'P', dev: false }));
    expect(host.querySelector('textarea')).toBeNull();
    expect(drafts.take('n/chat')?.text).toBe('viewer');
  });
});
