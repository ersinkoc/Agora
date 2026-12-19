// @vitest-environment jsdom
// ADR-0019 Amendment C, C3c (t-5509): the "Update everything" dialog on its own: your Agora gets the release, its machine takes it,
// your Agora restarts into it, then the other machines are handed on.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { UpdateActions, UpdateOffer } from '../net/nodeUpdate';
import type { AgentTileModel } from '../model';
import type { MachineModel } from '../net/view';
import { UpdateEverything } from './UpdateEverything';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLDivElement;
let root: Root;
beforeEach(() => { vi.useFakeTimers(); setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); document.body.innerHTML = ''; vi.useRealTimers(); });

const text = () => document.body.textContent?.replace(/[⁨⁩]/g, '') ?? '';
const button = (name: RegExp) => [...document.querySelectorAll('button')].find((b) => name.test(b.textContent ?? '')) as HTMLButtonElement | undefined;
const said = (key: string, args: Record<string, string>) => t(key, args).replace(/[\u2068\u2069]/g, '');
/** The restart of your Agora waits until `open()`, so a test draws the machine away before the hub answers (no race with the polls). */
const held = (actions: { restartHub: () => Promise<string> }) => {
  let open = () => {};
  const gate = new Promise<void>((r) => { open = r; });
  const restart = actions.restartHub;
  actions.restartHub = vi.fn(async () => { await gate; return restart(); });
  return () => open();
};
const state = (key: string) => document.querySelector(`[data-everything="${key}"]`)?.getAttribute('data-state');
const m = (id: string, over: Partial<MachineModel> = {}): MachineModel => ({
  id, name: id, os: 'linux', online: true, agentsRunning: 2, lastSeenMs: 0, build: '0.3.50', takesUpdates: true, releaseTarget: 't',
  updateChannel: 'stable', ...over,
});
const home = m('h', { hubLocal: true });
const entry = (version: string) => ({
  version, channel: 'stable', manifest: new TextEncoder().encode(`{"version":"${version}"}`),
  targets: [{ target: 't', file: 'agora', size: 3, sha256: 'a'.repeat(64) }],
});
const timing = { pollMs: 1, verdictMs: 60, giveUpMs: 400 };
// Advance the restart poll and Date.now together. Manifest hashing still finishes outside the fake clock.
const poll = async (ms = timing.pollMs) => {
  await act(async () => { await vi.advanceTimersByTimeAsync(ms); });
};

/** A hub on 0.3.50 that keeps 0.3.51 once asked and runs `after` once it restarted. */
function hub(after = '0.3.51') {
  let version = '0.3.50';
  let restarted = false;
  const actions = {
    releases: vi.fn(async () => ({ hubVersion: version, releases: [entry('0.3.51')] })),
    update: vi.fn(async (_node: string, _offer: UpdateOffer) => {}),
    keep: vi.fn(async (_version: string) => {}),
    restartHub: vi.fn(async () => { restarted = true; version = after; return '0.3.51'; }),
  } satisfies UpdateActions;
  return { actions, restarted: () => restarted, set: (v: string) => { version = v; } };
}

const show = (machines: MachineModel[], actions: ReturnType<typeof hub>['actions'], over: { kept?: boolean; live?: boolean; onMachines?: (e: unknown[], v: string) => void; agents?: AgentTileModel[] } = {}) =>
  act(() => root.render(<UpdateEverything version="0.3.51" kept={over.kept ?? false} hubVersion="0.3.50" home={home} machines={machines} agents={over.agents}
    live={over.live ?? true} actions={actions} onMachines={over.onMachines ?? (() => {})} onClose={() => {}} timing={timing} />));

describe('updating everything', () => {
  it('says each step in order before anything is sent, Cancel focused', () => {
    const { actions } = hub();
    show([home, m('a'), m('b')], actions);
    expect(text()).toContain('Update everything to Agora 0.3.51');
    expect(text()).toContain('Download Agora 0.3.51');
    expect(text()).toContain('h 0.3.50 → 0.3.51');
    expect(text()).toContain('Your Agora 0.3.50 → 0.3.51');
    expect(text()).toContain('Then 2 more machines, one at a time: a, b.');
    expect([...document.querySelectorAll('[data-everything]')].map((r) => r.getAttribute('data-everything'))).toEqual(['keep', 'home', 'hub']);
    expect(document.activeElement?.textContent).toBe('Cancel');
    expect(actions.keep).not.toHaveBeenCalled();
    expect(actions.update).not.toHaveBeenCalled();
  });

  it('says that agents confined to their folder stop, only when a machine of the run has one (t-6589, F2662)', () => {
    const { actions } = hub();
    const confined = (machineId: string) =>
      ({ id: `c-${machineId}`, name: 'claude · c', accent: '', machine: machineId, machineId, workspace: 'w', state: 'working', confinement: 'worktree' }) as AgentTileModel;
    const explain = () => document.getElementById('everything-explain')?.textContent;
    show([home, m('a')], actions);
    expect(explain()).toContain('Agents keep running. The first step');
    show([home, m('a')], actions, { agents: [confined('a')] });
    expect(explain()).toContain('Agents keep running, except those confined to their folder, which stop');
    show([home, m('a')], actions, { agents: [confined('h')] });
    expect(explain()).toContain('except those confined to their folder');
    // A machine that is not in the run (not updatable) does not change the line.
    show([home, m('a'), m('x', { takesUpdates: false })], actions, { agents: [confined('x')] });
    expect(explain()).toContain('Agents keep running. The first step');
  });

  it("gets the release, updates the hub's machine, restarts your Agora, then hands on the other machines", async () => {
    const { actions } = hub();
    const onMachines = vi.fn();
    show([home, m('a')], actions, { onMachines });
    await act(async () => { button(/^Update everything$/)!.click(); });
    await act(async () => { await vi.waitFor(() => expect(actions.update).toHaveBeenCalled()); });
    expect(actions.keep).toHaveBeenCalledWith('0.3.51');
    expect(actions.update.mock.calls.map((c) => [c[0], c[1].version])).toEqual([['h', '0.3.51']]);
    expect(actions.restartHub).not.toHaveBeenCalled();
    expect(state('home')).toBe('updating');
    // The machine comes back on the new version: then your Agora restarts.
    show([{ ...home, build: '0.3.51' }, m('a')], actions, { onMachines });
    await poll();
    await act(async () => { await vi.waitFor(() => expect(onMachines).toHaveBeenCalled()); });
    expect(actions.restartHub).toHaveBeenCalledTimes(1);
    expect(state('hub')).toBe('done');
    expect(onMachines).toHaveBeenCalledTimes(1);
    const [entries, version] = onMachines.mock.calls[0] as [{ machine: MachineModel; offer: UpdateOffer }[], string];
    expect(entries.map((e) => [e.machine.id, e.offer.version])).toEqual([['a', '0.3.51']]);
    expect(version).toBe('0.3.51');
  });

  it('marks your Agora done only once its machine has connected to it again, and says so calmly after a while (t-10673)', async () => {
    const { actions } = hub();
    const open = held(actions);
    const onMachines = vi.fn();
    const away = { ...home, build: '0.3.51', online: false };
    show([{ ...home, build: '0.3.51' }], actions, { kept: true, onMachines });
    await act(async () => { button(/^Update everything$/)!.click(); });
    // Your Agora restarts; its machine's Agora is not connected to the new one yet.
    show([away], actions, { kept: true, onMachines });
    await act(async () => { open(); });
    await poll();
    expect(actions.restartHub).toHaveBeenCalledTimes(1);
    expect(state('hub')).toBe('updating');
    expect(text()).toContain(said('everything-hub-waiting-machine', { version: '0.3.51', name: 'h' }));
    expect(text()).not.toContain('Everything runs 0.3.51 now.');
    show([{ ...home, build: '0.3.51' }], actions, { kept: true, onMachines });
    await poll();
    expect(state('hub')).toBe('done');
    expect(text()).toContain(said('everything-hub-done', { version: '0.3.51' }));
  });

  it('says calmly that your Agora\'s machine has not connected yet when it stays away', async () => {
    const { actions } = hub();
    const open = held(actions);
    const machineMs = 5;
    act(() => root.render(<UpdateEverything version="0.3.51" kept hubVersion="0.3.50" home={home} machines={[{ ...home, build: '0.3.51' }]}
      live actions={actions} onMachines={() => {}} onClose={() => {}} timing={{ ...timing, machineMs }} />));
    await act(async () => { button(/^Update everything$/)!.click(); });
    act(() => root.render(<UpdateEverything version="0.3.51" kept hubVersion="0.3.50" home={home} machines={[{ ...home, build: '0.3.51', online: false }]}
      live actions={actions} onMachines={() => {}} onClose={() => {}} timing={{ ...timing, machineMs }} />));
    await act(async () => { open(); });
    await poll(timing.pollMs + machineMs);
    expect(state('hub')).toBe('updating');
    await poll();
    expect(state('hub')).toBe('done');
    expect(text()).toContain(said('everything-hub-done-machine-late', { version: '0.3.51', name: 'h' }));
  });

  it("skips what is done already: a kept release, the hub's machine on the version", async () => {
    const { actions } = hub();
    show([{ ...home, build: '0.3.51' }], actions, { kept: true });
    expect(document.querySelector('[data-everything="keep"]')).toBeNull();
    await act(async () => { button(/^Update everything$/)!.click(); });
    await poll();
    expect(actions.keep).not.toHaveBeenCalled();
    expect(actions.update).not.toHaveBeenCalled();
    expect(state('home')).toBe('skipped');
    expect(text()).toContain('Everything runs 0.3.51 now.');
  });

  it('stops at a refused download and touches nothing else', async () => {
    const { actions } = hub();
    actions.keep.mockRejectedValueOnce({ code: 'update.signature' });
    show([home], actions);
    await act(async () => { button(/^Update everything$/)!.click(); });
    expect(state('keep')).toBe('failed');
    expect(text()).toContain('The new version did not pass its checks');
    expect(text()).toContain('Stopped here.');
    expect(actions.update).not.toHaveBeenCalled();
    expect(actions.restartHub).not.toHaveBeenCalled();
    expect(button(/^Close$/)).toBeTruthy();
  });

  it("stops when the hub's machine puts the version back, before your Agora restarts", async () => {
    const { actions } = hub();
    show([home], actions, { kept: true });
    await act(async () => { button(/^Update everything$/)!.click(); });
    await act(async () => { await vi.waitFor(() => expect(actions.update).toHaveBeenCalled()); });
    show([{ ...home, update: { version: '0.3.51', stage: 'put_back', code: '', atMs: 5 } }], actions, { kept: true });
    expect(state('home')).toBe('failed');
    expect(actions.restartHub).not.toHaveBeenCalled();
  });

  it('reads your Agora back on the old version after the drop as put back, and hands nothing on', async () => {
    const { actions } = hub('0.3.50');
    const onMachines = vi.fn();
    show([{ ...home, build: '0.3.51' }, m('a')], actions, { kept: true, onMachines });
    await act(async () => { button(/^Update everything$/)!.click(); });
    await poll();
    show([{ ...home, build: '0.3.51' }, m('a')], actions, { kept: true, onMachines, live: false });
    await poll();
    show([{ ...home, build: '0.3.51' }, m('a')], actions, { kept: true, onMachines, live: true });
    await poll();
    expect(state('hub')).toBe('failed');
    expect(text()).toContain('0.3.51 did not start, so your Agora went back to 0.3.50, and so did its machine.');
    expect(state('home')).toBe('failed');
    expect(text()).toContain('Went back to 0.3.50 with your Agora.');
    expect(onMachines).not.toHaveBeenCalled();
  });

  it('offers a separate tab during a disconnect and resumes the same update after recovery', async () => {
    const { actions } = hub();
    let offline = true;
    actions.releases.mockImplementation(async () => {
      if (offline) throw new Error();
      return { hubVersion: '0.3.51', releases: [entry('0.3.51')] };
    });
    show([{ ...home, build: '0.3.51' }], actions, { kept: true });
    await act(async () => { button(/^Update everything$/)!.click(); });
    await poll(timing.verdictMs - timing.pollMs);
    expect(document.querySelector('a[target="_blank"]')).toBeNull();
    await poll();
    expect(document.querySelector('a[target="_blank"]')?.getAttribute('href')).toBe(location.origin);
    offline = false;
    await poll();
    expect(state('hub')).toBe('done');
    expect(actions.restartHub).toHaveBeenCalledTimes(1);
    expect(document.querySelector('a[target="_blank"]')).toBeNull();
  });

  it('takes a restart whose answer was lost as it exited as the restart, and a refusal as a refusal', async () => {
    const lost = hub();
    lost.actions.restartHub.mockImplementationOnce(async () => { lost.set('0.3.51'); throw { code: 'node.offline' }; });
    show([{ ...home, build: '0.3.51' }], lost.actions, { kept: true });
    await act(async () => { button(/^Update everything$/)!.click(); });
    await poll();
    expect(state('hub')).toBe('done');

    act(() => root.unmount());
    root = createRoot(host);
    const refused = hub();
    refused.actions.restartHub.mockRejectedValueOnce({ code: 'update.hub_not_newer' });
    show([{ ...home, build: '0.3.51' }], refused.actions, { kept: true });
    await act(async () => { button(/^Update everything$/)!.click(); });
    expect(state('hub')).toBe('failed');
    expect(refused.actions.releases).not.toHaveBeenCalled();
  });

  it('ignores rapid double-click on Update everything before re-render (F516937)', () => {
    const keep = vi.fn(() => new Promise<void>(() => {}));
    const actions = { ...hub().actions, keep };
    show([home], actions, { kept: false });
    const btn = button(/^Update everything$/)!;
    act(() => {
      btn.click();
      btn.click();
    });
    expect(keep).toHaveBeenCalledTimes(1);
  });

  it('does not call actions.update if unmounted while actions.releases() is pending', async () => {
    let resolveReleases!: (v: { hubVersion: string; releases: ReturnType<typeof entry>[] }) => void;
    const h = hub();
    h.actions.releases.mockImplementationOnce(() => new Promise((r) => { resolveReleases = r; }));
    show([home], h.actions, { kept: true });
    await act(async () => { button(/^Update everything$/)!.click(); });
    act(() => root.unmount());
    await act(async () => { resolveReleases({ hubVersion: '0.3.50', releases: [entry('0.3.51')] }); });
    expect(h.actions.update).not.toHaveBeenCalled();
  });
});
