// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { TypingGate } from './source';
import { TypingBar } from './TypingBar';
import { TYPING_ASK, TYPING_FREE, TYPING_STATUS } from './TypingNeverAsk';
import { TypingOkContext, TypingOwnerContext } from './typingOk';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

// A machine that refused two keys for want of the owner's OK: the bar shows, and every answer to it is recorded.
function gate(): TypingGate & { calls: string[] } {
  const calls: string[] = [];
  const state = { holding: true, held: 2, cut: false, answering: false };
  return {
    calls, node: 'n1', ask: { scope: 'agent:a-1', commands: ['terminal.input'], kind: 'typing' },
    state: () => state, subscribe: () => () => {},
    release: () => calls.push('release'), drop: () => calls.push('drop'), answer: (on) => calls.push(`answer:${on}`), retry: () => calls.push('retry'),
  };
}

function show(owner: boolean, machine = 'laptop') {
  const g = gate();
  const give = vi.fn(async () => {});
  const refocus = vi.fn();
  act(() => root.render(
    <TypingOkContext.Provider value={give}><TypingOwnerContext.Provider value={owner}>
      <TypingBar gate={g} agent="claude · a-1" places={{ machine }} onAnswered={refocus} />
    </TypingOwnerContext.Provider></TypingOkContext.Provider>));
  return { g, give, refocus };
}

const link = () => [...document.querySelectorAll('[data-typing-bar] button')].find((b) => b.textContent === 'Never ask on this machine…') as HTMLButtonElement | undefined;
const sheet = () => document.querySelector('[data-typing-never]') as HTMLElement | null;
// The dialog gives focus back on the next turn of the event loop.
const settle = () => act(async () => { await new Promise((r) => setTimeout(r, 0)); });
const commands = () => [...(sheet()?.querySelectorAll('code') ?? [])].map((c) => c.textContent);

describe('"Never ask on this machine" (t-3854, ADR-0041 Amendment B, A2)', () => {
  it('the owner\'s bar opens a sheet that says what to run on that machine, how to undo it and check it, and the team-mode case', () => {
    show(true);
    expect(sheet()).toBeNull();
    act(() => link()!.click());
    expect(sheet()?.textContent).toContain('Never ask on laptop');
    expect(sheet()?.textContent).toContain('In a terminal on laptop, run:');
    expect(commands()).toEqual([TYPING_FREE, TYPING_ASK, TYPING_STATUS]);
    expect(TYPING_FREE).toBe('agora node typing free');
    expect(sheet()?.textContent).toContain('If a device on laptop is limited to some projects, the machine refuses this and keeps asking.');
  });

  it('changes nothing: no OK is signed, the waiting keys stay, and Close or Escape closes the sheet and gives the keyboard back', async () => {
    const { g, give, refocus } = show(true);
    act(() => link()!.click());
    const close = [...sheet()!.querySelectorAll('button')].find((b) => b.textContent === 'Close')!;
    act(() => close.click());
    expect(sheet()).toBeNull();
    await settle();
    expect(refocus).toHaveBeenCalledTimes(1);
    act(() => link()!.click());
    act(() => { sheet()!.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })); });
    expect(sheet()).toBeNull();
    await settle();
    expect(refocus).toHaveBeenCalledTimes(2);
    expect(document.querySelector('[data-typing-bar]')?.textContent).toContain('2 keys are waiting');
    expect(g.calls).toEqual([]);
    expect(give).not.toHaveBeenCalled();
  });

  it('names the machine as "this machine" when the pane does not know its name', () => {
    show(true, '');
    act(() => link()!.click());
    expect(sheet()?.textContent).toContain('Never ask on this machine');
  });

  it('is not offered in a member\'s bar: only the machine\'s owner can turn asking off there', () => {
    show(false);
    expect(document.querySelector('[data-typing-bar]')).not.toBeNull();
    expect(link()).toBeUndefined();
  });

  it('says the same in Turkish', () => {
    setLanguage('tr');
    show(true);
    const open = [...document.querySelectorAll('[data-typing-bar] button')].find((b) => b.textContent === 'Bu makinede hiç sorma…') as HTMLButtonElement;
    act(() => open.click());
    expect(sheet()?.textContent).toContain('laptop üzerinde hiç sorma');
    expect(commands()).toEqual([TYPING_FREE, TYPING_ASK, TYPING_STATUS]);
  });
});
