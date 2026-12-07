// @vitest-environment jsdom
// ADR-0041 Amendment C (t-3922): the window shows how each machine reports it gates typing, on its Machines row and in the bar's
// "Never ask" sheet, from the snapshot and the machine's own reports; an offline machine's as last known; its asking never follows it.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { agora } from '../gen/agora.js';
import { setLanguage, t } from '../i18n';
import { machineTypingKey, machineTypingOf } from '../net/machineTyping';
import { applyEvent, fromSnapshot, machines, type MachineModel } from '../net/view';
import { machinesPlace } from '../shell/MachinesPlace';
import type { PlaceProps } from '../shell/place';
import type { TypingGate } from '../terminal/source';
import { TypingBar } from '../terminal/TypingBar';
import { MachineTypingContext, TypingOkContext, TypingOwnerContext, type MachineTypingSeen } from '../terminal/typingOk';
import { MachineTypingLine } from './MachineTyping';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); document.body.replaceChildren(); });

const M = agora.v1.NodeTypingMode;
const report = (producerId: string, seq: number, mode: number, reason = '') =>
  ({ producerId, seq, atMs: 1000 + seq, body: 'nodeTyping' as const, nodeTyping: { mode, reason } });
const up = (gen: number, seq: number, reason = agora.v1.NodeLinkReason.NODE_LINK_REASON_OPENED) =>
  ({ producerId: 'hub', seq, atMs: 2000 + seq, body: 'nodeLink' as const, nodeLink: { nodeId: 'laptop', up: true, generation: gen, reason, lastHeardMs: 2000 + seq } });
const down = (gen: number, seq: number) =>
  ({ producerId: 'hub', seq, atMs: 2000 + seq, body: 'nodeLink' as const, nodeLink: { nodeId: 'laptop', up: false, generation: gen, reason: agora.v1.NodeLinkReason.NODE_LINK_REASON_CLOSED, lastHeardMs: 2000 + seq } });

describe('a machine\'s typing report as the window keeps it (ADR-0041 Amendment C)', () => {
  it('keeps the mode, and a reason only for UNREAD and only as a code it has words for', () => {
    expect(machineTypingOf(undefined)).toBeUndefined();
    expect(machineTypingOf({ mode: M.NODE_TYPING_MODE_UNSPECIFIED })).toBeUndefined();
    expect(machineTypingOf({ mode: 99 as agora.v1.NodeTypingMode })).toBeUndefined();
    expect(machineTypingOf({ mode: M.NODE_TYPING_MODE_FREE, reason: 'policy.unreadable' })).toEqual({ mode: 'free' });
    expect(machineTypingOf({ mode: M.NODE_TYPING_MODE_UNREAD, reason: 'policy.signed_commands_unparseable' }))
      .toEqual({ mode: 'unread', reason: 'policy.signed_commands_unparseable' });
    // Any other code, and words a machine or a hub might put there, read as the general "cannot be read" and never reach the screen.
    const odd = machineTypingOf({ mode: M.NODE_TYPING_MODE_UNREAD, reason: 'Run THIS now' });
    expect(odd).toEqual({ mode: 'unread' });
    expect(machineTypingKey(odd!)).toBe('machine-typing-unread');
    expect(machineTypingKey({ mode: 'unread', reason: 'policy.signed_commands_unparseable' })).toBe('machine-typing-unread-line');
    for (const mode of ['asks', 'free', 'team', 'unread'] as const) expect(t(machineTypingKey({ mode }))).not.toBe(machineTypingKey({ mode }));
  });

  it('comes from the snapshot and the machine\'s own reports; a hub\'s, or one that says nothing, changes nothing', () => {
    const v = fromSnapshot({ nodes: [
      { nodeId: 'laptop', hostname: 'Laptop', online: true, typing: { mode: M.NODE_TYPING_MODE_ASKS } },
      { nodeId: 'build', hostname: 'build', online: true },
    ] });
    const of = (id: string) => machines(v).find((m) => m.id === id)?.typing;
    expect(of('laptop')).toEqual({ mode: 'asks' });
    expect(of('build')).toBeUndefined();
    applyEvent(v, 1, report('laptop', 1, M.NODE_TYPING_MODE_FREE));
    expect(of('laptop')).toEqual({ mode: 'free' });
    applyEvent(v, 2, report('laptop', 2, M.NODE_TYPING_MODE_UNSPECIFIED));
    applyEvent(v, 3, report('hub', 3, M.NODE_TYPING_MODE_TEAM));
    expect(of('laptop')).toEqual({ mode: 'free' });
    expect(of('build')).toBeUndefined();
    // A start keeps it: the machine says it again after its start, and only a new link forgets it.
    applyEvent(v, 4, { producerId: 'laptop', seq: 4, atMs: 1100, body: 'nodeOnline' as const, nodeOnline: { nodeId: 'laptop', hostname: 'Laptop' } });
    expect(of('laptop')).toEqual({ mode: 'free' });
  });

  it('is kept as last known when the link ends and forgotten at a new link until the machine says it again, as on the hub', () => {
    const v = fromSnapshot({ nodes: [{ nodeId: 'laptop', hostname: 'Laptop', online: true }] });
    const of = () => machines(v).find((m) => m.id === 'laptop');
    applyEvent(v, 1, up(1, 1));
    applyEvent(v, 2, report('laptop', 1, M.NODE_TYPING_MODE_FREE));
    applyEvent(v, 3, down(1, 2));
    expect(of()?.online).toBe(false);
    expect(of()?.typing).toEqual({ mode: 'free' });
    applyEvent(v, 4, up(2, 3));
    expect(of()?.typing).toBeUndefined();
    applyEvent(v, 5, report('laptop', 2, M.NODE_TYPING_MODE_ASKS));
    expect(of()?.typing).toEqual({ mode: 'asks' });
    // A fact about an older link, or a replaced one, changes nothing.
    applyEvent(v, 6, up(1, 4));
    applyEvent(v, 7, up(2, 5, agora.v1.NodeLinkReason.NODE_LINK_REASON_REPLACED));
    expect(of()?.typing).toEqual({ mode: 'asks' });
  });
});

const machine = (over: Partial<MachineModel> = {}): MachineModel => ({ id: 'laptop', name: 'Laptop', os: 'macos', online: true, agentsRunning: 0, lastSeenMs: 0, ...over });
const line = () => host.querySelector('[data-machine-typing]');

describe('the Machines row (ADR-0041 Amendment C)', () => {
  it('says what an online machine reports, an offline one\'s as last known with when it was last heard, and nothing when none', () => {
    const now = 10 * 60_000;
    act(() => root.render(<MachineTypingLine online lastSeenMs={now} now={now} />));
    expect(line()).toBeNull();
    act(() => root.render(<MachineTypingLine typing={{ mode: 'free' }} online lastSeenMs={now} now={now} />));
    expect(line()?.textContent).toBe(t('machine-typing-reported', { state: t('machine-typing-free') }));
    expect(line()?.textContent).toContain('This machine reports');
    act(() => root.render(<MachineTypingLine typing={{ mode: 'team' }} online={false} lastSeenMs={now - 5 * 60_000} now={now} />));
    expect(line()?.textContent).toContain('Last known, as of 5 minutes ago');
    expect(line()?.textContent).toContain(t('machine-typing-team'));
    // Never heard (a snapshot that names no time): last known, with no time.
    act(() => root.render(<MachineTypingLine typing={{ mode: 'asks' }} online={false} lastSeenMs={0} now={now} />));
    expect(line()?.textContent).toBe(t('machine-typing-last-known-undated', { state: t('machine-typing-asks') }));
  });

  it('sits on the machine\'s row in Machines', () => {
    const Main = machinesPlace.Main;
    const state = { machines: [machine({ typing: { mode: 'unread', reason: 'policy.unreadable' } }), machine({ id: 'build', name: 'Build' })], fleet: [], now: 0 };
    act(() => root.render(<Main {...({ state, actions: { openAgent: () => {} }, nav: {} } as unknown as PlaceProps)} />));
    const row = (id: string) => host.querySelector(`.shell-machine[aria-labelledby="shell-m-${id}"]`);
    expect(host.querySelectorAll('.shell-machine').length).toBe(2);
    expect(row('laptop')?.querySelector('[data-machine-typing]')?.textContent).toContain(t('machine-typing-unread'));
    expect(row('build')?.querySelector('[data-machine-typing]')).toBeNull();
  });
});

// A machine that refused two keys for want of the owner's OK.
function gate(): TypingGate & { calls: string[] } {
  const calls: string[] = [];
  const state = { holding: true, held: 2, cut: false, answering: false };
  return {
    calls, node: 'n1', ask: { scope: 'agent:a-1', commands: ['terminal.input'], kind: 'typing' },
    state: () => state, subscribe: () => () => {},
    release: () => calls.push('release'), drop: () => calls.push('drop'), answer: (on) => calls.push(`answer:${on}`), retry: () => calls.push('retry'),
  };
}

describe('the bar\'s "Never ask" sheet (ADR-0041 Amendment C)', () => {
  const show = (seen: ReadonlyMap<string, MachineTypingSeen>) => {
    const g = gate();
    act(() => root.render(
      <TypingOkContext.Provider value={vi.fn(async () => {})}><TypingOwnerContext.Provider value><MachineTypingContext.Provider value={seen}>
        <TypingBar gate={g} agent="claude · a-1" places={{ machine: 'laptop' }} onAnswered={() => {}} />
      </MachineTypingContext.Provider></TypingOwnerContext.Provider></TypingOkContext.Provider>));
    const open = [...document.querySelectorAll('[data-typing-bar] button')].find((b) => b.textContent === t('typing-never-open')) as HTMLButtonElement;
    act(() => open.click());
    return g;
  };
  const reported = () => document.querySelector('[data-typing-reported]');

  it('says what the machine reports above what to run there, and nothing for a machine that has not', () => {
    show(new Map([['n1', { typing: { mode: 'asks' }, online: true, lastSeenMs: 0 }]]));
    expect(reported()?.textContent).toBe(t('machine-typing-reported', { state: t('machine-typing-asks') }));
    act(() => root.unmount());
    root = createRoot(host);
    show(new Map([['other', { typing: { mode: 'free' }, online: true, lastSeenMs: 0 }]]));
    expect(document.querySelector('[data-typing-never]')).not.toBeNull();
    expect(reported()).toBeNull();
  });

  it('does not change the asking: a machine that reports "never asks" and still refuses gets the same bar', () => {
    const g = show(new Map([['n1', { typing: { mode: 'free' }, online: true, lastSeenMs: 0 }]]));
    expect(reported()?.textContent).toContain(t('machine-typing-free'));
    expect(document.querySelector('[data-typing-bar]')?.textContent).toContain('2 keys are waiting');
    expect(g.calls).toEqual([]);
  });
});
