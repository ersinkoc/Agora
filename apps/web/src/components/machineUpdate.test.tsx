// @vitest-environment jsdom
// ADR-0019 Amendment A (t-645): updating one machine from the window. The dialog says what will happen before anything is sent (the
// versions, the channel, the agents that keep running, the restart), sends exactly the offer, then follows the machine's own word.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { UpdateActions, UpdateOffer } from '../net/nodeUpdate';
import type { AgentTileModel } from '../model';
import type { MachineModel } from '../net/view';
import { MachineUpdate } from './MachineUpdate';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLDivElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); document.body.innerHTML = ''; });

const settle = async () => { await act(async () => { await new Promise((r) => setTimeout(r, 0)); }); };
const text = () => document.body.textContent?.replace(/[⁨⁩]/g, '') ?? '';
const button = (name: RegExp) => [...document.querySelectorAll('button')].find((b) => name.test(b.textContent ?? '')) as HTMLButtonElement | undefined;

const machine = (over: Partial<MachineModel> = {}): MachineModel => ({
  id: 'mac', name: 'mac', os: 'macos', online: true, agentsRunning: 2, lastSeenMs: 1, build: '0.3.49', takesUpdates: true,
  releaseTarget: 'aarch64-apple-darwin', updateChannel: 'stable', ...over,
});
const offer: UpdateOffer = { version: '0.3.50', channel: 'stable', target: 'aarch64-apple-darwin', manifestSha256: 'c'.repeat(64), binarySha256: 'd'.repeat(64), size: 3 };
const actions = (update: UpdateActions['update']): UpdateActions => ({ releases: async () => ({ releases: [], hubVersion: '0.3.50' }), update });
const show = (m: MachineModel, a: UpdateActions, onClose = () => {}, hubVersion = '0.3.50') =>
  act(() => root.render(<MachineUpdate machine={m} offer={offer} hubVersion={hubVersion} actions={a} onClose={onClose} />));

describe('updating a machine', () => {
  it('says what will happen before anything is sent, with Cancel focused', async () => {
    const update = vi.fn(async () => {});
    show(machine(), actions(update));
    await settle();
    const shown = text();
    expect(shown).toContain('Update mac to 0.3.50');
    expect(shown).toContain('0.3.49 → 0.3.50');
    expect(shown).toContain('Stable');
    expect(shown).toContain('Its 2 agents keep running.');
    expect(shown).not.toContain('confined');
    expect(shown).toContain('restarts Agora on it');
    expect(shown).toContain('If this machine also runs your Agora'); // decision 9: the window does not know which machine runs it
    expect(shown).toContain('starts with 0.3.50 the next time it starts');
    expect(document.activeElement?.textContent).toBe('Cancel');
    expect(update).not.toHaveBeenCalled();
  });

  it('says which of its agents stop: the confined ones (F2662)', async () => {
    const agents = [{ id: 'a1', name: 'claude · a1', accent: '', machine: 'mac', machineId: 'mac', workspace: 'w', state: 'working', confinement: 'worktree-offline' }] as AgentTileModel[];
    act(() => root.render(<MachineUpdate machine={machine()} agents={agents} offer={offer} hubVersion="0.3.50" actions={actions(vi.fn(async () => {}))} onClose={() => {}} />));
    await settle();
    expect(text()).toContain('Its 1 agent confined to its folder stops, and comes back as its Resume setting says. The other 1 keeps running.');
    expect(text()).not.toContain('Its 2 agents keep running.');
  });

  it('sends exactly the offer, then follows the machine until it runs the new version', async () => {
    const update = vi.fn(async () => {});
    const a = actions(update);
    show(machine(), a);
    await act(async () => { button(/^Update to 0\.3\.50/)!.click(); });
    await settle();
    expect(update).toHaveBeenCalledWith('mac', offer);
    expect(text()).toContain('The machine is checking the update');
    show(machine({ update: { version: '0.3.50', stage: 'restarting', code: '', atMs: 2 } }), a);
    expect(text()).toContain('Restarting Agora on the machine with the new version');
    show(machine({ build: '0.3.50', update: { version: '0.3.50', stage: 'restarting', code: '', atMs: 2 } }), a);
    expect(text()).toContain('The machine runs 0.3.50 now.');
  });

  it('keeps the build at confirmation through success and refusal, then reads it anew on reopen (F519197)', async () => {
    const next = { ...offer, version: '0.3.97' };
    const a = actions(async () => {});
    const render = (m: MachineModel) => act(() => root.render(
      <MachineUpdate machine={m} offer={next} hubVersion="0.3.97" actions={a} onClose={() => {}} />,
    ));
    render(machine({ build: '0.3.95' }));
    render(machine({ build: '0.3.96' }));
    expect(text()).toContain('0.3.96 → 0.3.97');
    await act(async () => { button(/^Update to/)!.click(); });
    render(machine({ build: '0.3.97' }));
    expect(text()).toContain('The machine runs 0.3.97 now.');
    expect(text()).toContain('0.3.96 → 0.3.97');
    render(machine({ build: '0.3.95', update: { version: '0.3.97', stage: 'refused', code: 'update.busy', atMs: 2 } }));
    expect(text()).toContain('0.3.96 → 0.3.97');
    act(() => root.render(null));
    render(machine({ build: '0.3.95' }));
    expect(text()).toContain('0.3.95 → 0.3.97');
  });

  it('words a refusal, a put-back and a hub that runs an older version', async () => {
    const a = actions(async () => {});
    show(machine(), a);
    await act(async () => { button(/^Update to/)!.click(); });
    await settle();
    show(machine({ update: { version: '0.3.50', stage: 'refused', code: 'update.supervisor_too_old', atMs: 2 } }), a);
    expect(document.querySelector('[role="alert"]')?.textContent).toContain('Restart its service once');
    show(machine({ update: { version: '0.3.50', stage: 'put_back', code: '', atMs: 3 } }), a);
    expect(text()).toContain('went back to the version it ran');
    act(() => root.unmount());
    root = createRoot(host);
    const unavailable = actions(async () => { throw { code: 'update.not_available' }; });
    show(machine(), unavailable);
    await act(async () => { button(/^Update to/)!.click(); });
    await settle();
    expect(document.querySelector('[role="alert"]')?.textContent).toContain('Your Agora no longer keeps 0.3.50 (or its download ended early)');
    show(machine({ build: '0.3.48' }), unavailable);
    expect(text()).toContain('0.3.48 → 0.3.50');
    act(() => root.unmount());
    root = createRoot(host);
    show(machine(), actions(async () => { throw { code: 'update.not_available' }; }), () => {}, '0.3.49');
    await act(async () => { button(/^Update to/)!.click(); });
    await settle();
    expect(document.querySelector('[role="alert"]')?.textContent).toContain('Your Agora runs 0.3.49, older than 0.3.50: update it first');
  });

  it('shows only what the machine says after this send, not an earlier attempt of the same version', async () => {
    const a = actions(async () => {});
    const earlier = { version: '0.3.50', stage: 'refused', code: 'update.busy', atMs: 7 };
    show(machine({ update: earlier }), a);
    await act(async () => { button(/^Update to/)!.click(); });
    await settle();
    expect(text()).toContain('The machine is checking the update');
    expect(document.querySelector('[role="alert"]')).toBeNull();
    show(machine({ update: { version: '0.3.50', stage: 'downloading', code: '', atMs: 8 } }), a);
    expect(text()).toContain('Downloading the new version');
  });

  it('names the machine by its id too when that differs, and says when it is out of reach before its restart', async () => {
    const a = actions(async () => {});
    show(machine({ id: 'mac-2', name: 'mac' }), a);
    expect(text()).toContain('mac mac-2');
    await act(async () => { button(/^Update to/)!.click(); });
    await settle();
    show(machine({ id: 'mac-2', name: 'mac', online: false }), a);
    expect(text()).toContain('The machine is out of reach now');
    show(machine({ id: 'mac-2', name: 'mac', online: false, update: { version: '0.3.50', stage: 'restarting', code: '', atMs: 3 } }), a);
    expect(text()).not.toContain('out of reach');
  });

  it('offers no confirm while the live machine no longer fits the offer: offline, not taking updates, or already on it or newer', () => {
    const a = actions(async () => {});
    for (const over of [{ online: false }, { takesUpdates: false }, { build: '0.3.50' }, { build: '0.3.52' }]) {
      show(machine(over), a);
      expect(button(/^Update to/)!.disabled, JSON.stringify(over)).toBe(true);
      expect(text()).toContain('The machine has changed since this was opened');
    }
    show(machine(), a);
    expect(button(/^Update to/)!.disabled).toBe(false);
    expect(text()).not.toContain('has changed');
  });

  it("says it is the hub's machine only in that machine's dialog once the hub marked one, and the general sentence when none is", () => {
    const a = actions(async () => {});
    const at = (hubMachine?: string) => act(() => root.render(<MachineUpdate machine={machine()} offer={offer} hubVersion="0.3.50" hubMachine={hubMachine} actions={a} onClose={() => {}} />));
    at('mac');
    expect(text()).toContain('This machine also runs your Agora');
    expect(text()).not.toContain('If this machine also runs');
    at('blackview');
    expect(text()).not.toContain('runs your Agora');
    at(undefined);
    expect(text()).toContain('If this machine also runs your Agora');
  });

  it('is done once back on the new version without a done word, and says a put-back said after that', async () => {
    const a = actions(async () => {});
    show(machine(), a);
    await act(async () => { button(/^Update to/)!.click(); });
    await settle();
    show(machine({ build: '0.3.50', update: { version: '0.3.50', stage: 'restarting', code: '', atMs: 2 } }), a);
    expect(text()).toContain('The machine runs 0.3.50 now.');
    show(machine({ build: '0.3.50', update: { version: '0.3.50', stage: 'put_back', code: '', atMs: 3 } }), a);
    expect(text()).not.toContain('The machine runs 0.3.50 now.');
    expect(document.querySelector('[role="alert"]')?.textContent).toContain('went back to the version it ran');
  });
});

it('only suggests checking a Linux restart that stays online on the old version past the normal wait', async () => {
  const update = vi.fn(async () => {});
  const a = actions(update);
  const old = machine({ os: 'Linux', releaseTarget: 'x86_64-unknown-linux-gnu' });
  const restarting = { ...old, update: { version: offer.version, stage: 'restarting' as const, code: '', atMs: 1 } };
  show(old, a);
  await settle();
  await act(async () => { button(/^Update to 0/)!.click(); });
  vi.useFakeTimers();
  try {
    for (const other of [{ ...restarting, os: 'macos' }, { ...restarting, os: 'windows' },
      { ...restarting, build: undefined }, { ...restarting, update: { ...restarting.update, version: '0.3.48' } }]) {
      show(other, a);
      act(() => { vi.advanceTimersByTime(100_000); });
      expect(text()).not.toContain('agora status');
    }
    show(restarting, a);
    act(() => { vi.advanceTimersByTime(89_999); });
    expect(text()).not.toContain('agora status');
    act(() => { vi.advanceTimersByTime(1); });
    expect(text()).toContain('agora status');
    show({ ...restarting, online: false }, a);
    expect(text()).not.toContain('agora status');
    show(restarting, a);
    expect(text()).not.toContain('agora status');
    show({ ...restarting, build: offer.version }, a);
    act(() => { vi.advanceTimersByTime(100_000); });
    expect(text()).not.toContain('agora status');
    expect(text()).toContain('The machine runs 0.3.50 now.');
    expect(update).toHaveBeenCalledTimes(1);
  } finally { vi.useRealTimers(); }
});
