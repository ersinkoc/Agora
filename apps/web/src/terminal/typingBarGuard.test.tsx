// @vitest-environment jsdom
import { describe, it, expect, vi } from 'vitest';
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { TypingBar } from './TypingBar';
import { TypingOkContext, TypingOwnerContext } from './typingOk';
import type { TypingGate } from './source';

(globalThis as Record<string, unknown>).IS_REACT_ACT_ENVIRONMENT = true;

function makeGate(): TypingGate & { dropped: number; released: number } {
  let snap = { holding: true, held: 3, cut: false, answering: false };
  const listeners = new Set<() => void>();
  return {
    node: 'node-1',
    ask: { scope: 'agent:node-1/a1', commands: ['terminal.input'], kind: 'typing' },
    dropped: 0,
    released: 0,
    subscribe: (fn) => {
      listeners.add(fn);
      return () => { listeners.delete(fn); };
    },
    state: () => snap,
    answer: (v) => {
      snap = { ...snap, answering: v };
      for (const l of listeners) l();
    },
    release() { this.released++; },
    drop() { this.dropped++; },
    retry: () => {},
  };
}

describe('TypingBar double-submit guard', () => {
  it('blocks synchronous second Allow click and Not now click while give is in flight, and recovers on failure', async () => {
    let rejectFirst!: (err: unknown) => void;
    let resolveSecond!: () => void;
    const give = vi
      .fn()
      .mockImplementationOnce(() => new Promise<void>((_, rej) => { rejectFirst = rej; }))
      .mockImplementationOnce(() => new Promise<void>((res) => { resolveSecond = res; }));

    const gate = makeGate();
    const div = document.createElement('div');
    document.body.appendChild(div);
    const root = createRoot(div);

    await act(async () => {
      root.render(
        <TypingOwnerContext.Provider value={true}>
          <TypingOkContext.Provider value={give}>
            <TypingBar gate={gate} agent="a1" onAnswered={() => {}} />
          </TypingOkContext.Provider>
        </TypingOwnerContext.Provider>,
      );
    });

    const buttons = [...div.querySelectorAll('button')];
    const allowBtn = buttons.find((b) => b.classList.contains('button--primary'))!;
    const laterBtn = buttons.find((b) => b.className === 'button')!;

    await act(async () => {
      allowBtn.click();
      allowBtn.click();
      laterBtn.click();
    });

    expect(give).toHaveBeenCalledTimes(1);
    expect(gate.dropped).toBe(0);

    await act(async () => {
      rejectFirst(new Error('network error'));
    });

    await act(async () => {
      allowBtn.click();
    });
    expect(give).toHaveBeenCalledTimes(2);

    await act(async () => {
      resolveSecond();
    });
    expect(gate.released).toBe(1);

    await act(async () => { root.unmount(); });
    div.remove();
  });

  it('transitions holding false -> true -> false -> true without violating Rules of Hooks', async () => {
    let snap = { holding: false, held: 0, cut: false, answering: false };
    const listeners = new Set<() => void>();
    const gate: TypingGate & { setHolding: (h: boolean) => void } = {
      node: 'node-1',
      ask: { scope: 'agent:node-1/a1', commands: ['terminal.input'], kind: 'typing' },
      subscribe: (fn) => {
        listeners.add(fn);
        return () => { listeners.delete(fn); };
      },
      state: () => snap,
      answer: (v) => {
        snap = { ...snap, answering: v };
        for (const l of listeners) l();
      },
      release() {},
      drop() {},
      retry: () => {},
      setHolding(h: boolean) {
        snap = { ...snap, holding: h, held: h ? 2 : 0 };
        for (const l of listeners) l();
      },
    };
    const div = document.createElement('div');
    document.body.appendChild(div);
    const root = createRoot(div);

    await act(async () => {
      root.render(
        <TypingOwnerContext.Provider value={true}>
          <TypingOkContext.Provider value={async () => {}}>
            <TypingBar gate={gate} agent="a1" onAnswered={() => {}} />
          </TypingOkContext.Provider>
        </TypingOwnerContext.Provider>,
      );
    });
    expect(div.querySelector('[data-typing-bar]')).toBeNull();

    await act(async () => { gate.setHolding(true); });
    expect(div.querySelector('[data-typing-bar]')).not.toBeNull();

    await act(async () => { gate.setHolding(false); });
    expect(div.querySelector('[data-typing-bar]')).toBeNull();

    await act(async () => { gate.setHolding(true); });
    expect(div.querySelector('[data-typing-bar]')).not.toBeNull();

    await act(async () => { root.unmount(); });
    div.remove();
  });

  it('resets busy state on gate switch and ignores stale allow completion after switch or unmount', async () => {
    let reject1!: (err: unknown) => void;
    let resolve2!: () => void;
    const give = vi
      .fn()
      .mockImplementationOnce(() => new Promise<void>((_, rej) => { reject1 = rej; }))
      .mockImplementationOnce(() => new Promise<void>((res) => { resolve2 = res; }));

    const gate1 = makeGate();
    const gate2 = makeGate();
    const onAnswered = vi.fn();
    const div = document.createElement('div');
    document.body.appendChild(div);
    const root = createRoot(div);

    const renderBar = (gate: TypingGate) => (
      <TypingOwnerContext.Provider value={true}>
        <TypingOkContext.Provider value={give}>
          <TypingBar gate={gate} agent="a1" onAnswered={onAnswered} />
        </TypingOkContext.Provider>
      </TypingOwnerContext.Provider>
    );

    await act(async () => { root.render(renderBar(gate1)); });
    await act(async () => { div.querySelector<HTMLButtonElement>('button.button--primary')!.click(); });

    await act(async () => { root.render(renderBar(gate2)); });
    await act(async () => { div.querySelector<HTMLButtonElement>('button.button--primary')!.click(); });
    expect(give).toHaveBeenCalledTimes(2);

    await act(async () => { reject1(new Error('stale')); await Promise.resolve(); });
    expect(div.querySelector('[role="alert"]')).toBeNull();
    expect(onAnswered).not.toHaveBeenCalled();

    await act(async () => { root.unmount(); });
    await act(async () => { resolve2(); await Promise.resolve(); });
    expect(gate2.released).toBe(0);
    expect(onAnswered).not.toHaveBeenCalled();
    div.remove();
  });
});
