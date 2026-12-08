// @vitest-environment jsdom
// t-4565 (t-3728 leftover "No keyboard path to Allow"): Ctrl+Shift+X (⌘⇧X on a Mac) takes the keyboard from the terminal to its typing
// bar, a key no terminal program can receive. Focus lands on the bar itself, never on Allow, so a key typed right after it answers
// nothing; Tab and Shift+Tab stay inside the bar, Esc gives the keyboard back to the terminal with the keys still waiting, and no key
// pressed on the bar reaches the terminal or the window, except one that would also reach past a terminal. With no bar the chord passes
// on untouched.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import { commandById } from '../keys/commands';
import { canRun, listenForKeys } from '../keys/registry';
import { keyStore } from '../keys/store';
import type { TypingGate } from './source';
import { TypingBar } from './TypingBar';
import { TypingOkContext, TypingOwnerContext } from './typingOk';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
let stop: () => void;
beforeEach(() => {
  setLanguage('en'); localStorage.clear();
  host = document.createElement('div'); document.body.append(host); root = createRoot(host);
  stop = listenForKeys({ map: () => keyStore.state().map, mac: false });
});
afterEach(() => { stop(); act(() => root.unmount()); host.remove(); });

function gate(): TypingGate & { calls: string[] } {
  const calls: string[] = [];
  const state = { holding: true, held: 2, cut: false, answering: false };
  return {
    calls, node: 'n1', ask: { scope: 'agent:a-1', commands: ['terminal.input'], kind: 'typing' },
    state: () => state, subscribe: () => () => {},
    release: () => calls.push('release'), drop: () => calls.push('drop'), answer: (on) => calls.push(`answer:${on}`), retry: () => calls.push('retry'),
  };
}

// A terminal as the window draws one: the xterm's text area in a terminal frame, with the bar beside it when the machine asks.
function show(bar: boolean) {
  const g = gate();
  const give = vi.fn(async () => {});
  const typed: string[] = [];
  const back = vi.fn(() => (document.querySelector('.xterm textarea') as HTMLElement).focus());
  act(() => root.render(
    <TypingOkContext.Provider value={give}><TypingOwnerContext.Provider value={true}>
      <div className="terminal-frame">
        {/* What the program would get: xterm passes a Ctrl+Shift+letter or ⌘ key on to the window (renderer.ts), never to the program. */}
        <div className="xterm"><textarea aria-label="terminal" onKeyDown={(e) => { if (!(e.ctrlKey && e.shiftKey) && !e.metaKey) typed.push(e.key); }} /></div>
        {bar && <TypingBar gate={g} agent="claude · a-1" places={{ machine: 'laptop' }} onAnswered={back} />}
      </div>
    </TypingOwnerContext.Provider></TypingOkContext.Provider>));
  const term = document.querySelector('.xterm textarea') as HTMLTextAreaElement;
  act(() => term.focus());
  return { g, give, typed, back, term };
}

const press = (el: Element, key: string, mods: { ctrl?: boolean; shift?: boolean; meta?: boolean } = {}) => {
  const e = new KeyboardEvent('keydown', { key, code: key.length === 1 ? `Key${key.toUpperCase()}` : key, ctrlKey: !!mods.ctrl, shiftKey: !!mods.shift, metaKey: !!mods.meta, bubbles: true, cancelable: true });
  act(() => { el.dispatchEvent(e); });
  return e;
};
const bar = () => document.querySelector('[data-typing-bar]') as HTMLElement;
const focusables = () => [...bar().querySelectorAll<HTMLElement>('button:not([disabled]), [role=radio][tabindex="0"], [role=switch]')];

describe('the typing bar from the keyboard (t-4565)', () => {
  it('is a command with Ctrl+Shift+X and ⌘⇧X, which a terminal program never receives', () => {
    expect(commandById('typing.focus-bar')?.keys).toEqual(['ctrl+shift+x', 'shift+meta+x']);
  });

  it('Ctrl+Shift+X in the terminal moves the keyboard to the bar itself, not to Allow, and the bar is named by its question', () => {
    const { typed, term, give } = show(true);
    const e = press(term, 'X', { ctrl: true, shift: true });
    expect(e.defaultPrevented).toBe(true);
    expect(document.activeElement).toBe(bar());
    expect(bar().getAttribute('aria-labelledby')).toBeTruthy();
    // Enter and Space right after the chord press nothing: the bar, not a button, has the keyboard.
    press(bar(), 'Enter'); press(bar(), ' ');
    expect(give).not.toHaveBeenCalled();
    expect(typed).toEqual([]);
  });

  it('with no bar on screen the chord passes on untouched', () => {
    const { term } = show(false);
    expect(canRun('typing.focus-bar')).toBe(false);
    const e = press(term, 'X', { ctrl: true, shift: true });
    expect(e.defaultPrevented).toBe(false);
    expect(document.activeElement).toBe(term);
  });

  it('Tab and Shift+Tab stay inside the bar; Esc gives the keyboard back to the terminal and the keys still wait', () => {
    const { term, g, back } = show(true);
    press(term, 'X', { ctrl: true, shift: true });
    const all = focusables();
    expect(all.length).toBeGreaterThan(2);
    const last = all.at(-1) as HTMLElement, first = all[0] as HTMLElement;
    act(() => last.focus());
    const tab = press(last, 'Tab');
    expect(tab.defaultPrevented).toBe(true);
    expect(document.activeElement).toBe(first);
    press(first, 'Tab', { shift: true });
    expect(document.activeElement).toBe(last);
    press(last, 'Escape');
    expect(back).toHaveBeenCalledTimes(1);
    expect(document.activeElement).toBe(term);
    expect(g.calls).toEqual([]);
  });

  it('a key pressed on the bar reaches neither the terminal nor the window, unless it would reach past a terminal too', () => {
    const { typed, term } = show(true);
    press(term, 'X', { ctrl: true, shift: true });
    const heard: string[] = [];
    const listen = (e: KeyboardEvent) => heard.push(e.key);
    window.addEventListener('keydown', listen);
    try {
      press(bar(), 'a'); press(bar(), 'n'); press(bar(), 'k', { ctrl: true });
      press(bar(), 'K', { ctrl: true, shift: true });
    } finally { window.removeEventListener('keydown', listen); }
    expect(typed).toEqual([]);
    expect(heard).toEqual(['K']);
  });
});
