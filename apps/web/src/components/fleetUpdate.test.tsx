// @vitest-environment jsdom
// ADR-0019 Amendment A decision 8 (t-645 step 3): the whole-fleet dialog on its own.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { UpdateActions, UpdateOffer } from '../net/nodeUpdate';
import type { MachineModel } from '../net/view';
import { FleetUpdate } from './FleetUpdate';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLDivElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); document.body.innerHTML = ''; });

const settle = async () => { await act(async () => { await new Promise((r) => setTimeout(r, 0)); }); };
const text = () => document.body.textContent?.replace(/[⁨⁩]/g, '') ?? '';
const button = (name: RegExp) => [...document.querySelectorAll('button')].find((b) => name.test(b.textContent ?? '')) as HTMLButtonElement | undefined;
const offer: UpdateOffer = { version: '0.3.50', channel: 'stable', target: 't', manifestSha256: 'c'.repeat(64), binarySha256: 'd'.repeat(64), size: 3 };
const m = (id: string, over: Partial<MachineModel> = {}): MachineModel => ({
  id, name: id, os: 'linux', online: true, agentsRunning: 1, lastSeenMs: 0, build: '0.3.49', takesUpdates: true, releaseTarget: 't',
  updateChannel: 'stable', ...over,
});
const done = (id: string, atMs: number) => m(id, { build: '0.3.50', update: { version: '0.3.50', stage: 'done', code: '', atMs } });
const ids = ['a', 'b', 'c'];
const entries = ids.map((id) => ({ machine: m(id), offer }));
const show = (machines: MachineModel[], update: UpdateActions['update'], hubMachine?: string, onClose = () => {}) =>
  act(() => root.render(<FleetUpdate machines={machines} entries={entries} hubVersion="0.3.50" hubMachine={hubMachine}
    actions={{ releases: async () => ({ releases: [], hubVersion: '0.3.50' }), update }} onClose={onClose} />));

describe('updating the whole fleet', () => {
  it('lists each machine with its versions and the hub version, all chosen, Cancel focused, nothing sent', async () => {
    const update = vi.fn(async (_node: string) => {});
    show(ids.map((id) => m(id)), update);
    await settle();
    expect(text()).toContain('Update 3 machines');
    expect(text()).toContain('Your Agora runs 0.3.50');
    expect(text()).toContain('a 0.3.49 → 0.3.50');
    expect(text()).toContain('If one of these machines also runs your Agora');
    expect(document.activeElement?.textContent).toBe('Cancel');
    expect([...document.querySelectorAll<HTMLInputElement>('input[type="checkbox"]')].map((c) => c.checked)).toEqual([true, true, true]);
    act(() => document.querySelector<HTMLInputElement>('input[aria-label="b"]')!.click());
    expect(button(/^Update 2 machines/)).toBeTruthy();
    expect(update).not.toHaveBeenCalled();
  });

  // ADR-0019 Amendment C, C3c: the rest of "Update everything", already confirmed there, starts at once with every machine.
  it('starts at once with every machine when it continues Update everything', async () => {
    const update = vi.fn(async (_node: string) => {});
    act(() => root.render(<FleetUpdate machines={ids.map((id) => m(id))} entries={entries} hubVersion="0.3.50" autoStart
      actions={{ releases: async () => ({ releases: [], hubVersion: '0.3.50' }), update }} onClose={() => {}} />));
    await settle();
    expect(update.mock.calls.map((c) => c[0])).toEqual(['a']);
    expect(button(/^Stop after this machine/)).toBeTruthy();
  });

  it('takes the hub machine last and says what that does there', () => {
    show(ids.map((id) => m(id)), async () => {}, 'a');
    const rows = [...document.querySelectorAll('.fleet-update__row')].map((r) => r.textContent?.replace(/[⁨⁩]/g, '').split(' ')[0]);
    expect(rows).toEqual(['b', 'c', 'a']);
    expect(text()).toContain('Runs your Agora, so it goes last');
    expect(text()).not.toContain('If one of these machines also runs your Agora');
  });

  // The rest of "Update everything": the hub's machine is known and already done, so no machine here runs your Agora.
  it('says nothing of your Agora when its machine is known and not in the list', () => {
    show(ids.map((id) => m(id)), async () => {}, 'home');
    expect(text()).not.toContain('If one of these machines also runs your Agora');
    expect(text()).not.toContain('Runs your Agora');
  });

  it('stops after the machine in hand, never in the middle of it', async () => {
    const update = vi.fn(async (_node: string) => {});
    show(ids.map((id) => m(id)), update);
    await act(async () => { button(/^Update 3 machines/)!.click(); });
    await settle();
    expect(update).toHaveBeenCalledTimes(1);
    act(() => button(/^Stop after this machine/)!.click());
    expect(button(/^Stops after this machine/)!.disabled).toBe(true);
    show([done('a', 4), m('b'), m('c')], update);
    await settle();
    expect(update).toHaveBeenCalledTimes(1);
    expect(text()).toContain('Stopped. The machines after it were not asked.');
    expect(text()).toContain('The machine runs 0.3.50 now.');
  });

  it('skips a machine already on the version, and stops at one that no longer fits when its turn comes', async () => {
    const update = vi.fn(async (_node: string) => {});
    show(ids.map((id) => m(id)), update);
    await act(async () => { button(/^Update 3 machines/)!.click(); });
    await settle();
    // While a is updated, b got there by itself and c went offline.
    show([done('a', 4), m('b', { build: '0.3.50' }), m('c', { online: false })], update);
    await settle();
    expect(update.mock.calls.map((c) => c[0])).toEqual(['a']);
    expect(text()).toContain('Already runs 0.3.50 or a newer one.');
    expect(text()).toContain('c did not update, so the machines after it were not asked.');
    expect(text()).toContain('No longer fits');
  });

  it('a refusal when asked stops the rest and says why', async () => {
    const update = vi.fn(async (node: string) => { if (node === 'a') throw { code: 'update.supervisor_too_old' }; });
    show(ids.map((id) => m(id)), update);
    await act(async () => { button(/^Update 3 machines/)!.click(); });
    await settle();
    expect(update).toHaveBeenCalledTimes(1);
    expect(document.querySelector('[role="alert"]')?.textContent).toContain('Restart its service once');
    expect(text()).toContain('a did not update');
    expect(text().match(/Not asked\./g)).toHaveLength(2);
  });

  it.each([
    ['continues when the new version is reported before command completion', true, 'done'],
    ['stops when rollback is reported before command completion', true, 'put_back'],
    ['continues when command completion arrives first', false, 'done'],
  ] as const)('%s', async (_title, eventFirst, stage) => {
    let acknowledge!: () => void;
    const pending = new Promise<void>((resolve) => { acknowledge = resolve; });
    const update = vi.fn(async (id: string) => { if (id === 'a') await pending; });
    const unlock = () => act(async () => { acknowledge(); });
    const initial = [m('a'), m('b')];
    const picked = initial.map((machine) => ({ machine, offer }));
    const draw = (machines: MachineModel[]) => act(async () => {
      root.render(<FleetUpdate machines={machines} entries={picked} hubVersion="0.3.50"
        actions={{ releases: async () => ({ releases: [], hubVersion: '0.3.50' }), update }} onClose={() => {}} />);
    });
    const report = () => draw([
      m('a', { build: stage === 'done' ? offer.version : '0.3.49', update: { version: offer.version, atMs: 9, stage, code: '' } }),
      m('b'),
    ]);

    await draw(initial);
    const confirm = button(/^Update 2 machines/);
    expect(confirm).toBeDefined();
    await act(async () => { confirm?.click(); });
    expect(update.mock.calls.map(([id]) => id)).toEqual(['a']);
    if (eventFirst) await report(); else await unlock();
    expect(update.mock.calls.map(([id]) => id)).toEqual(['a']);
    if (eventFirst) await unlock(); else await report();

    if (stage === 'done') {
      expect(update.mock.calls.map(([id]) => id)).toEqual(['a', 'b']);
    } else {
      const summary = document.querySelector('[role="status"]')?.textContent ?? '';
      expect(summary.replace(/[\u2068\u2069]/g, '')).toBe('a did not update, so the machines after it were not asked.');
      expect(update.mock.calls.map(([id]) => id)).toEqual(['a']);
    }
  });

  it('a machine counted done that is put back later stops the rest at it, also while the next one is updated', async () => {
    const update = vi.fn(async (_node: string) => {});
    show(ids.map((id) => m(id)), update);
    await act(async () => { button(/^Update 3 machines/)!.click(); });
    await settle();
    // a is back on the new version without a done word (an older program): b is asked.
    show([m('a', { build: '0.3.50', update: { version: '0.3.50', stage: 'restarting', code: '', atMs: 3 } }), m('b'), m('c')], update);
    await settle();
    expect(update.mock.calls.map((c) => c[0])).toEqual(['a', 'b']);
    // While b updates, a says its new program did not stay up: b finishes on its machine, c is never asked.
    show([m('a', { update: { version: '0.3.50', stage: 'put_back', code: '', atMs: 9 } }), m('b'), m('c')], update);
    await settle();
    show([m('a', { update: { version: '0.3.50', stage: 'put_back', code: '', atMs: 9 } }), done('b', 12), m('c')], update);
    await settle();
    expect(update.mock.calls.map((c) => c[0])).toEqual(['a', 'b']);
    expect(text()).toContain('a did not update, so the machines after it were not asked.');
    expect(text()).toContain('went back to the version it ran');
  });
});

it('shows a slow Linux restart only for the live step and forgets the hint on refusal', async () => {
  const update = vi.fn(async (_node: string) => {});
  show(ids.map(id => m(id)), update);
  await settle();
  await act(async () => { button(/^Update 3 machines/)!.click(); });
  const restarting = m('a', { update: { version: offer.version, stage: 'restarting', code: '', atMs: 10 } });
  vi.useFakeTimers();
  try {
    show([restarting, m('b'), m('c')], update);
    act(() => { vi.advanceTimersByTime(90_000); });
    expect(text()).toContain('agora status');
    show([m('b'), m('c')], update);
    expect(text()).not.toContain('agora status');
    show([m('a', { update: { version: offer.version, stage: 'refused', code: 'error', atMs: 12 } }), m('b'), m('c')], update);
    expect(text()).not.toContain('agora status');
    expect(update).toHaveBeenCalledTimes(1);
  } finally { vi.useRealTimers(); }
});
