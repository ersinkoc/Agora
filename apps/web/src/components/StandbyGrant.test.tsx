// @vitest-environment jsdom
import { act, StrictMode } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import { setTakeOverAccess, type TakeOverAccess } from '../net/standbyGrant';
import type { MachineModel } from '../net/view';
import { noStandbyUpToDate, StandbyFollowingLine, StandbyWarning, takeOverItems, TakeOverConfirm, TakeOverLine } from './StandbyGrant';
import { applyEvent, followingOf, fromSnapshot, machines } from '../net/view';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); setTakeOverAccess(undefined); document.body.replaceChildren(); });

const machine = (over: Partial<MachineModel> = {}): MachineModel => ({ id: 'build', name: 'Build server', os: 'linux', online: true, agentsRunning: 0, lastSeenMs: 0, ...over });
const dialog = () => document.querySelector('[data-take-over-confirm]') as HTMLElement | null;
const button = (text: string) => [...document.querySelectorAll('button')].find((b) => b.textContent?.trim() === text);
const flush = () => act(async () => { await Promise.resolve(); await Promise.resolve(); });

describe('the machine card\'s "take over" (ADR-0086 Amendment B, t-947)', () => {
  it('is offered only where the window can sign it, never for the hub\'s own machine, and says which way it goes', () => {
    const access: TakeOverAccess = { set: vi.fn() };
    const ask = vi.fn();
    expect(takeOverItems(machine(), undefined, ask)).toEqual([]);
    expect(takeOverItems(machine({ hubLocal: true }), access, ask)).toEqual([]);
    const [allow] = takeOverItems(machine(), access, ask);
    expect(allow?.label).toBe(t('take-over-menu-allow'));
    allow?.run?.();
    expect(ask).toHaveBeenCalledWith({ machine: machine(), allow: true });
    const [stop] = takeOverItems(machine({ takeOver: { allowed: true, serial: 1, signer: 'b' } }), access, ask);
    expect(stop?.label).toBe(t('take-over-menu-stop'));
  });

  it('shows the card\'s line only while the machine may take over', () => {
    act(() => root.render(<TakeOverLine m={machine()} />));
    expect(host.textContent).toBe('');
    act(() => root.render(<TakeOverLine m={machine({ takeOver: { allowed: true, serial: 1, signer: 'b' } })} />));
    expect(host.textContent).toBe(t('take-over-line'));
    act(() => root.render(<TakeOverLine m={machine({ takeOver: { allowed: false, serial: 2, signer: 'b' } })} />));
    expect(host.textContent).toBe('');
  });

  it('asks first with Cancel focused, changes it only on the press, and closes once the hub took it', async () => {
    const set = vi.fn(async () => undefined);
    setTakeOverAccess({ set });
    const onClose = vi.fn();
    act(() => root.render(<TakeOverConfirm ask={{ machine: machine(), allow: true }} onClose={onClose} />));
    expect(dialog()?.textContent).toContain(t('take-over-allow-title', { name: 'Build server' }));
    expect(document.activeElement).toBe(button(t('take-over-cancel')));
    expect(set).not.toHaveBeenCalled();
    await act(async () => { button(t('take-over-allow-confirm'))?.click(); });
    await flush();
    expect(set).toHaveBeenCalledWith('build', true);
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('says why when the hub refused, and stays open', async () => {
    setTakeOverAccess({ set: async () => 'hub.standby_untrusted' });
    const onClose = vi.fn();
    act(() => root.render(<TakeOverConfirm ask={{ machine: machine({ takeOver: { allowed: true, serial: 1, signer: 'b' } }), allow: false }} onClose={onClose} />));
    expect(dialog()?.textContent).toContain(t('take-over-stop-title', { name: 'Build server' }));
    await act(async () => { button(t('take-over-stop-confirm'))?.click(); });
    await flush();
    expect(dialog()?.textContent).toContain(t('take-over-failed-untrusted'));
    expect(onClose).not.toHaveBeenCalled();
    act(() => button(t('take-over-cancel'))?.click());
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('completes and closes under React StrictMode (F516912)', async () => {
    setTakeOverAccess({ set: async () => undefined });
    const onClose = vi.fn();
    await act(async () => root.render(<StrictMode><TakeOverConfirm ask={{ machine: machine(), allow: true }} onClose={onClose} /></StrictMode>));
    await act(async () => { button(t('take-over-allow-confirm'))?.click(); });
    await flush();
    expect(onClose).toHaveBeenCalledTimes(1);
  });
});

describe('how the standby machine follows (t-947 4d-4)', () => {
  const now = Date.UTC(2026, 11, 4, 12, 0);
  it('says it on the card, with since when for "behind", and nothing for a machine that keeps no copy (or a window not the owner\'s)', () => {
    act(() => root.render(<StandbyFollowingLine m={machine()} now={now} />));
    expect(host.textContent).toBe('');
    act(() => root.render(<StandbyFollowingLine m={machine({ following: { state: 'up-to-date', sinceMs: now } })} now={now} />));
    expect(host.textContent).toBe('Standby machine: up to date');
    act(() => root.render(<StandbyFollowingLine m={machine({ following: { state: 'behind', sinceMs: now - 60_000 } })} now={now} />));
    expect(host.textContent).toMatch(/^Standby machine: behind since /);
    act(() => root.render(<StandbyFollowingLine m={machine({ following: { state: 'behind', sinceMs: 0 } })} now={now} />));
    expect(host.textContent).toBe('Standby machine: behind');
    act(() => root.render(<StandbyFollowingLine m={machine({ following: { state: 'not-connected', sinceMs: 0 } })} now={now} />));
    expect(host.textContent).toBe('Standby machine: not connected');
    expect(host.textContent).not.toMatch(/hub|node|replica/i);
  });

  it('points only the owner to the local check, putting a missing signed address first', () => {
    const m = machine({ following: { state: 'up-to-date', sinceMs: now } });
    const check = () => host.querySelector('[data-standby-check]')?.textContent;
    act(() => root.render(<StandbyFollowingLine m={machine()} now={now} owner />));
    expect(check()).toBeUndefined();
    act(() => root.render(<StandbyFollowingLine m={m} now={now} owner={false} confirmAddressFirst />));
    expect(check()).toBeUndefined();
    act(() => root.render(<StandbyFollowingLine m={m} now={now} owner confirmAddressFirst />));
    expect(check()).toMatch(/^Confirm .*address first.*agora status.*Build server/);
    act(() => root.render(<StandbyFollowingLine m={m} now={now} owner />));
    expect(check()).toMatch(/^Run agora status.*Build server/);
  });

  it('warns only when every standby machine is behind or not connected', () => {
    const up = machine({ id: 'a', following: { state: 'up-to-date', sinceMs: 1 } });
    const behind = machine({ id: 'b', following: { state: 'behind', sinceMs: 1 } });
    const gone = machine({ id: 'c', following: { state: 'not-connected', sinceMs: 0 } });
    const plain = machine({ id: 'd' });
    expect(noStandbyUpToDate([plain])).toBe(false);
    expect(noStandbyUpToDate([up, behind, plain])).toBe(false);
    expect(noStandbyUpToDate([behind, gone, plain])).toBe(true);
    act(() => root.render(<StandbyWarning machines={[up, behind]} />));
    expect(host.textContent).toBe('');
    act(() => root.render(<StandbyWarning machines={[behind, gone]} />));
    expect(host.querySelector('[data-standby-warning]')?.textContent).toBe(t('standby-warning'));
  });

  it('reads the snapshot and the hub\'s own event only, and nothing for "unspecified"', () => {
    expect(followingOf(0, 5)).toBeUndefined();
    expect(followingOf(3, 5)).toEqual({ state: 'not-connected', sinceMs: 5 });
    const v = fromSnapshot({ nodes: [
      { nodeId: 'laptop', hostname: 'laptop', online: true, standbyFollowing: 1, standbyFollowingSinceMs: 700 },
      { nodeId: 'build', hostname: 'build', online: true },
    ] });
    const of = (id: string) => machines(v).find((m) => m.id === id)?.following;
    expect(of('laptop')).toEqual({ state: 'up-to-date', sinceMs: 700 });
    expect(of('build')).toBeUndefined();
    const change = (producer: string, state: number) => ({ producerId: producer, seq: 1, atMs: 900, body: 'standbyFollowingChanged' as const, standbyFollowingChanged: { nodeId: 'laptop', state } });
    applyEvent(v, 1, change('laptop', 2));
    expect(of('laptop')?.state).toBe('up-to-date');
    applyEvent(v, 2, change('hub', 2));
    expect(of('laptop')).toEqual({ state: 'behind', sinceMs: 900 });
    applyEvent(v, 3, change('hub', 0));
    expect(of('laptop')).toBeUndefined();
  });

  it('resets TakeOverConfirm busy and ignores stale onClose when target machine changes in flight', async () => {
    let resolveFirst!: (v: string | undefined) => void;
    const set = vi.fn().mockImplementationOnce(() => new Promise<string | undefined>((res) => { resolveFirst = res; }));
    const onClose = vi.fn();
    setTakeOverAccess({ set });

    await act(async () => { root.render(<TakeOverConfirm ask={{ machine: machine({ id: 'm1' }), allow: true }} onClose={onClose} />); });
    const confirm = [...document.body.querySelectorAll<HTMLButtonElement>('[data-take-over-confirm] button')].find((b) => !b.hasAttribute('data-take-over-cancel'))!;
    await act(async () => { confirm.click(); });
    expect(set).toHaveBeenCalledTimes(1);

    await act(async () => { root.render(<TakeOverConfirm ask={{ machine: machine({ id: 'm2' }), allow: false }} onClose={onClose} />); });
    const cancel2 = document.body.querySelector<HTMLButtonElement>('[data-take-over-cancel]')!;
    expect(cancel2.disabled).toBe(false);

    await act(async () => { resolveFirst(undefined); });
    expect(onClose).not.toHaveBeenCalled();
  });
});

// F519017 (t-14047): the signed permission was sent and no answer came: the confirm says it may be in force, for allow and for stop; a
// refusal keeps its words.
describe('a take-over permission whose answer was lost', () => {
  const said = async (allow: boolean, result: Awaited<ReturnType<TakeOverAccess['set']>>) => {
    setTakeOverAccess({ set: vi.fn(async () => result) });
    act(() => root.render(<TakeOverConfirm ask={{ machine: machine(), allow }} onClose={() => {}} />));
    await act(async () => button(t(allow ? 'take-over-allow-confirm' : 'take-over-stop-confirm'))?.click());
    await flush();
    return document.querySelector('[role=alert]')?.textContent ?? '';
  };
  it('says it may be in force, and a refusal still says it was not changed', async () => {
    expect(await said(true, { unanswered: true })).toBe(t('take-over-unanswered-allow'));
    expect(await said(false, { unanswered: true })).toBe(t('take-over-unanswered-stop'));
    expect(await said(true, 'hub.standby_stale')).toBe(t('take-over-failed-changed'));
    expect(t('take-over-unanswered-allow')).not.toBe(t('take-over-failed'));
  });
});
