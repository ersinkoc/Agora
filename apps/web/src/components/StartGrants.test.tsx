// @vitest-environment jsdom
import { act, StrictMode } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import { CommandError } from '../net/live';
import { setStartGrantAccess, startGrantAccess, START_GRANT_CAPABILITY, type StartGrantAccess, type StartGrantInForce } from '../net/startGrant';
import type { MachineModel } from '../net/view';
import { CoordinatorGrantDialog, StartGrantConfirm, StartGrantDialog, StartGrantLines, startGrantItems, untilText, useMachineStartGrants } from './StartGrants';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); setStartGrantAccess(undefined); document.body.replaceChildren(); });

const machine = (over: Partial<MachineModel> = {}): MachineModel => ({
  id: 'build', name: 'Build server', os: 'linux', online: true, agentsRunning: 0, lastSeenMs: 0, capabilities: [START_GRANT_CAPABILITY], ...over,
});
const inForce = (over: Partial<StartGrantInForce> = {}): StartGrantInForce => ({
  projectId: 'github.com/acme/shop', grantId: 'g', who: ['any', 'leader'], kinds: ['codex'], folders: ['/home/me/shop'], skipPermissions: true,
  maxRunning: 6, startsPerHour: 20, quotaPercent: 80, expiresAtMs: Date.UTC(2026, 11, 20), running: 2, startsThisHour: 1, ...over,
});
const access = (over: Partial<StartGrantAccess> = {}): StartGrantAccess => ({
  projects: () => [{ projectId: 'github.com/acme/shop', name: 'shop', path: '/home/me/shop' }],
  list: vi.fn(async () => []),
  kinds: vi.fn(async () => [{ kind: 'claude-code', name: 'Claude Code' }, { kind: 'codex', name: 'Codex' }]),
  set: vi.fn(async () => undefined),
  end: vi.fn(async () => undefined),
  stopStarted: vi.fn(async () => undefined),
  ...over,
});
const button = (text: string) => [...document.querySelectorAll('button')].find((b) => b.textContent?.trim() === text);
const flush = () => act(async () => { for (let i = 0; i < 4; i++) await Promise.resolve(); });

describe('agents starting agents on the machine card (ADR-0170, t-5861 step 4)', () => {
  it('is offered only where the window can sign and the machine keeps such permissions, with end and stop per project', () => {
    const ask = vi.fn();
    const a = access();
    expect(startGrantItems(machine(), undefined, [], ask)).toEqual([]);
    expect(startGrantItems(machine({ capabilities: [] }), a, [], ask)).toEqual([]);
    expect(startGrantItems(machine({ online: false }), a, [], ask)).toEqual([]);
    expect(startGrantItems(machine(), a, [], ask).map((i) => i.label)).toEqual([t('start-grant-menu-set')]);
    const labels = startGrantItems(machine(), a, [inForce()], ask).map((i) => i.label);
    expect(labels).toEqual([t('start-grant-menu-set'), t('start-grant-menu-change', { project: 'shop' }),
      t('start-grant-menu-end', { project: 'shop' }), t('start-grant-menu-stop', { project: 'shop', count: 2 })]);
    // Nothing running: no stop.
    expect(startGrantItems(machine(), a, [inForce({ running: 0 })], ask)).toHaveLength(3);
  });

  it('shows a line per project where agents may start agents, only in the owner\'s window', () => {
    act(() => root.render(<StartGrantLines m={machine()} grants={[inForce()]} now={0} />));
    expect(host.textContent).toBe('');
    setStartGrantAccess(access());
    act(() => root.render(<StartGrantLines m={machine()} grants={[inForce()]} now={0} />));
    expect(host.textContent).toContain('Agents start agents in shop');
    expect(host.textContent).toContain('2 running');
  });

  it('says until which day, with the time only within a day and never the time zone', () => {
    const now = Date.UTC(2026, 10, 15, 12, 0);
    expect(untilText(Date.UTC(2026, 10, 20, 0, 13), now)).not.toMatch(/GMT|UTC|:/);
    expect(untilText(Date.UTC(2026, 10, 20, 0, 13), now)).toMatch(/20/);
    expect(untilText(now + 3 * 3_600_000, now)).toMatch(/:/);
    expect(untilText(now + 3 * 3_600_000, now)).not.toMatch(/GMT|UTC/);
  });

  it('signs with the defaults: the project\'s folder, both who, every installed agent, 7 days, the limits of the decision', async () => {
    const a = access();
    setStartGrantAccess(a);
    const onClose = vi.fn();
    const onDone = vi.fn();
    act(() => root.render(<StartGrantDialog ask={{ what: 'set', machine: machine() }} onClose={onClose} onDone={onDone} />));
    await flush();
    expect(document.body.textContent).toContain('Claude Code');
    await act(async () => { button(t('start-grant-confirm'))?.click(); });
    await flush();
    expect(a.set).toHaveBeenCalledWith({
      nodeId: 'build', projectId: 'github.com/acme/shop', who: ['any', 'leader'], kinds: ['claude-code', 'codex'], folders: ['/home/me/shop'],
      skipPermissions: true, maxRunning: 6, startsPerHour: 20, quotaPercent: 80, days: 7,
    });
    expect(onDone).toHaveBeenCalledTimes(1);
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('cannot sign without who, says why, and keeps the machine\'s refusal on screen', async () => {
    const a = access({ set: vi.fn(async () => 'approval.signature_invalid') });
    setStartGrantAccess(a);
    const onClose = vi.fn();
    act(() => root.render(<StartGrantDialog ask={{ what: 'set', machine: machine() }} onClose={onClose} onDone={() => {}} />));
    await flush();
    const boxes = [...document.querySelectorAll<HTMLInputElement>('input[type=checkbox]')];
    act(() => { boxes[0]?.click(); });
    act(() => { boxes[1]?.click(); });
    expect(document.body.textContent).toContain(t('start-grant-problem-who'));
    expect(button(t('start-grant-confirm'))?.disabled).toBe(true);
    act(() => { boxes[0]?.click(); });
    await act(async () => { button(t('start-grant-confirm'))?.click(); });
    await flush();
    expect(document.body.textContent).toContain(t('start-grant-failed-signature'));
    expect(onClose).not.toHaveBeenCalled();
  });

  it('ends a permission or stops what agents started only on the press, and closes once the machine took it', async () => {
    const a = access();
    setStartGrantAccess(a);
    const onClose = vi.fn();
    act(() => root.render(<StartGrantConfirm ask={{ what: 'stop', machine: machine(), projectId: 'github.com/acme/shop', running: 2 }} onClose={onClose} onDone={() => {}} />));
    expect(document.activeElement).toBe(button(t('start-grant-cancel')));
    expect(a.stopStarted).not.toHaveBeenCalled();
    await act(async () => { button(t('start-grant-stop-confirm'))?.click(); });
    await flush();
    expect(a.stopStarted).toHaveBeenCalledWith('build', 'github.com/acme/shop');
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('completes and closes StartGrantConfirm and StartGrantDialog under React StrictMode (F516913)', async () => {
    setStartGrantAccess(access());
    const done1 = vi.fn(), close1 = vi.fn();
    await act(async () => root.render(<StrictMode><StartGrantConfirm ask={{ what: 'stop', machine: machine(), projectId: 'github.com/acme/shop', running: 2 }} onClose={close1} onDone={done1} /></StrictMode>));
    await act(async () => { button(t('start-grant-stop-confirm'))?.click(); });
    await flush();
    expect(done1).toHaveBeenCalledTimes(1);
    expect(close1).toHaveBeenCalledTimes(1);

    const done2 = vi.fn(), close2 = vi.fn();
    await act(async () => root.render(<StrictMode><StartGrantDialog ask={{ what: 'set', machine: machine() }} onClose={close2} onDone={done2} /></StrictMode>));
    await flush();
    await act(async () => { button(t('start-grant-confirm'))?.click(); });
    await flush();
    expect(done2).toHaveBeenCalledTimes(1);
    expect(close2).toHaveBeenCalledTimes(1);
  });
});

describe('the coordinator preset', () => {
  const projectId = 'github.com/acme/coordination';
  const machines = [
    machine({ id: 'linux', name: 'Linux server' }),
    machine({ id: 'mac', name: 'Mac' }),
    machine({ id: 'offline', name: 'Offline', online: false }),
  ];
  const byName = (name: string) => [...document.querySelectorAll('label')].find((label) => label.textContent?.trim() === name)
    ?.querySelector<HTMLInputElement>('input');
  const selectFields = () => [...document.querySelectorAll<HTMLSelectElement>('[data-coordinator-grant] select')];
  const choose = (control: HTMLSelectElement | undefined, value: string) => {
    if (!control) throw new Error('Missing fixture control');
    control.value = value;
    control.dispatchEvent(new Event('change', { bubbles: true }));
  };
  const show = () => act(() => root.render(<CoordinatorGrantDialog projectId={projectId}
    leader="Sam" machines={machines} onClose={() => {}} onDone={() => {}} />));

  it('uses the leader project and each chosen destination, and retries only a refused machine', async () => {
    const set = vi.fn<StartGrantAccess['set']>()
      .mockResolvedValueOnce(undefined).mockResolvedValueOnce('hub.unreachable').mockResolvedValueOnce(undefined);
    const a = access({
      projects: (node) => [
        { projectId, name: 'Coordination', path: `/${node}/coordination` },
        { projectId: 'github.com/acme/build', name: 'Build', path: `/${node}/build` },
      ],
      set,
    });
    setStartGrantAccess(a);
    show();
    expect(byName('Offline')).toBeUndefined();
    expect(button(t('coordinator-grant-confirm'))?.disabled).toBe(true);
    act(() => { byName('Linux server')?.click(); byName('Mac')?.click(); });
    await flush();
    const [linuxFolder, linuxKind, macFolder, macKind] = selectFields();
    act(() => {
      choose(linuxFolder, '/linux/build');
      choose(linuxKind, 'codex');
      choose(macFolder, '/mac/build');
      choose(macKind, 'claude-code');
    });
    expect(set).not.toHaveBeenCalled();
    await act(async () => { button(t('coordinator-grant-confirm'))?.click(); });
    await flush();
    expect(set.mock.calls.map(([r]) => r)).toEqual([
      { nodeId: 'linux', projectId, who: ['leader'], kinds: ['codex'], folders: ['/linux/build'],
        skipPermissions: false, maxRunning: 6, startsPerHour: 20, quotaPercent: 80, days: 7 },
      { nodeId: 'mac', projectId, who: ['leader'], kinds: ['claude-code'], folders: ['/mac/build'],
        skipPermissions: false, maxRunning: 6, startsPerHour: 20, quotaPercent: 80, days: 7 },
    ]);
    expect(document.querySelector('[data-coordinator-grant] [role=alert]')).not.toBeNull();
    await act(async () => { button(t('coordinator-grant-confirm'))?.click(); });
    await flush();
    expect(set.mock.calls.map(([r]) => r.nodeId)).toEqual(['linux', 'mac', 'mac']);
    expect(button(t('coordinator-grant-confirm'))?.disabled).toBe(true);
  });

  it('leaves a permission already kept by the machine alone', async () => {
    const a = access({ list: vi.fn(async () => [inForce({ projectId })]) });
    setStartGrantAccess(a);
    show();
    act(() => { byName('Linux server')?.click(); });
    await flush();
    expect(document.body.textContent).toContain(t('coordinator-grant-existing'));
    expect(button(t('coordinator-grant-confirm'))?.disabled).toBe(true);
    expect(a.set).not.toHaveBeenCalled();
  });

  it('ignores double-clicks on confirm before re-render', async () => {
    let resolveSet!: () => void;
    const set = vi.fn(() => new Promise<undefined>((r) => { resolveSet = () => r(undefined); }));
    setStartGrantAccess(access({
      projects: () => [{ projectId, name: 'shop', path: '/linux/build' }],
      kinds: vi.fn(async () => [{ kind: 'codex', name: 'Codex' }]),
      set,
    }));
    show();
    act(() => { byName('Linux server')?.click(); });
    await flush();
    const btn = button(t('coordinator-grant-confirm'))!;
    await act(async () => {
      btn.click();
      btn.click();
    });
    await flush();
    expect(set).toHaveBeenCalledTimes(1);
    await act(async () => { resolveSet(); });
    await flush();
  });
});

describe('useMachineStartGrants', () => {
  it('ignores late list() resolution after offered becomes false', async () => {
    let resolveA!: (g: StartGrantInForce[]) => void;
    const list = vi.fn((node: string) => {
      if (node === 'ctrl') return Promise.resolve([inForce({ projectId: 'p-ctrl' })]);
      return new Promise<StartGrantInForce[]>((r) => { resolveA = r; });
    });
    setStartGrantAccess(access({ list }));
    function Probe({ m }: { m: MachineModel }) {
      const { grants } = useMachineStartGrants(m);
      return <div data-probe="">{grants.map((g) => g.projectId).join(',')}</div>;
    }
    const mount = (m: MachineModel) => act(async () => {
      if (!root) { host = document.createElement('div'); document.body.append(host); root = createRoot(host); }
      root.render(<Probe m={m} />);
    });
    await mount(machine({ id: 'A', capabilities: [START_GRANT_CAPABILITY] }));
    await mount(machine({ id: 'B', online: false, capabilities: [] }));
    await act(async () => { resolveA([inForce({ projectId: 'p-stale-A' })]); });
    await flush();
    expect(host.querySelector('[data-probe]')?.textContent).toBe('');
  });

  it('matches ask.projectId against machine projects when differing by case or .git suffix', async () => {
    setStartGrantAccess(access({
      projects: () => [{ projectId: 'github.com/org/repo#1', name: 'my-repo', path: '/home/a/repo' }],
    }));
    await act(async () => {
      root.render(<StartGrantDialog
        ask={{ what: 'set', machine: machine(), projectId: 'github.com/Org/Repo.git#1' }}
        onClose={() => undefined}
        onDone={() => undefined}
      />);
    });
    expect(document.body.textContent).toContain('/home/a/repo');
    expect(document.body.textContent).toContain('my-repo');
  });
});

// F519016 (t-14047): a change whose answer was lost may have been done: it is said so for what it was, the card reads the permissions
// again, and a list that could not be read is said as not known, never as none, until a read works (again once the link is live).
describe('a start permission whose answer was lost', () => {
  const device = {} as Parameters<typeof startGrantAccess>[1];
  const real = (command: (node: string) => Promise<never>) => startGrantAccess(command, device, () => [{ projectId: 'p', name: 'shop', path: '/x' }]);
  const confirm = async (what: 'end' | 'stop', fail: () => Error) => {
    setStartGrantAccess(real(async () => { throw fail(); }));
    const onDone = vi.fn();
    await act(async () => root.render(<StartGrantConfirm ask={{ what, machine: machine(), projectId: 'p', running: 2 }} onClose={() => {}} onDone={onDone} />));
    await act(async () => button(t(what === 'end' ? 'start-grant-end-confirm' : 'start-grant-stop-confirm'))?.click());
    await flush();
    return { text: document.body.textContent ?? '', onDone };
  };

  it('says it may have been done, for what it was, and reads the list again', async () => {
    const end = await confirm('end', () => new CommandError('node.offline', {}, true));
    expect(end.text).toContain(t('start-grant-unanswered-end'));
    expect(end.text).not.toContain(t('start-grant-failed'));
    expect(end.onDone).toHaveBeenCalledTimes(1);
    const stop = await confirm('stop', () => new CommandError('node.timeout'));
    expect(stop.text).toContain(t('start-grant-unanswered-stop'));
    expect(stop.onDone).toHaveBeenCalledTimes(1);
    // An answer that refuses keeps its own words, and nothing is read again for it.
    const refused = await confirm('end', () => new CommandError('agent.start_not_granted'));
    expect(refused.text).toContain(t('start-grant-failed-ended'));
    expect(refused.text).not.toContain(t('start-grant-unanswered-end'));
    expect(refused.onDone).not.toHaveBeenCalled();
    expect(t('start-grant-unanswered-set')).not.toBe(t('start-grant-unanswered-end'));
  });

  it('shows a list that could not be read as not known, and reads it again once the link is live', async () => {
    let fail = true;
    const list = vi.fn(async () => { if (fail) throw new CommandError('node.offline', {}, true); return [inForce({ projectId: 'github.com/acme/shop' })]; });
    setStartGrantAccess(access({ list }));
    function Card({ live }: { live: boolean }) {
      const { grants, known } = useMachineStartGrants(machine(), live);
      return <StartGrantLines m={machine()} grants={grants} now={0} known={known} />;
    }
    await act(async () => root.render(<Card live />));
    await flush();
    expect(host.querySelector('[data-start-grant-unknown]')?.textContent).toBe(t('start-grant-unknown'));
    expect(host.querySelector('[data-start-grant]')).toBeNull();
    // Not read again at once (the timer's first read is seconds away: the next test).
    expect(list).toHaveBeenCalledTimes(1);
    await act(async () => root.render(<Card live={false} />));
    fail = false;
    await act(async () => root.render(<Card live />));
    await flush();
    expect(list).toHaveBeenCalledTimes(2);
    expect(host.querySelector('[data-start-grant-unknown]')).toBeNull();
    expect(host.querySelector('[data-start-grant]')).not.toBeNull();
    // Known now: the link's next return asks nothing.
    await act(async () => root.render(<Card live={false} />));
    await act(async () => root.render(<Card live />));
    await flush();
    expect(list).toHaveBeenCalledTimes(2);
  });

  it('reads an unknown list again by itself, slowly, until a read works, and then asks nothing', async () => {
    vi.useFakeTimers();
    try {
      let fails = 2;
      const list = vi.fn(async () => { if (fails-- > 0) throw new CommandError('node.timeout'); return [inForce({ projectId: 'github.com/acme/shop', running: 1 })]; });
      const a = access({ list });
      setStartGrantAccess(a);
      let menu: string[] = [];
      function Card() {
        const { grants, known } = useMachineStartGrants(machine());
        menu = startGrantItems(machine(), a, grants, () => {}).map((i) => i.label);
        return <StartGrantLines m={machine()} grants={grants} now={0} known={known} />;
      }
      await act(async () => root.render(<Card />));
      await flush();
      expect(list).toHaveBeenCalledTimes(1);
      expect(host.querySelector('[data-start-grant-unknown]')?.textContent).toBe(t('start-grant-unknown'));
      await act(async () => { vi.advanceTimersByTime(4_999); });
      expect(list).toHaveBeenCalledTimes(1);
      await act(async () => { vi.advanceTimersByTime(1); });
      await flush();
      expect(list).toHaveBeenCalledTimes(2);
      expect(host.querySelector('[data-start-grant-unknown]')).not.toBeNull();
      await act(async () => { vi.advanceTimersByTime(15_000); });
      await flush();
      expect(list).toHaveBeenCalledTimes(3);
      expect(host.querySelector('[data-start-grant-unknown]')).toBeNull();
      expect(host.querySelector('[data-start-grant]')).not.toBeNull();
      expect(menu).toContain(t('start-grant-menu-end', { project: 'shop' }));
      await act(async () => { vi.advanceTimersByTime(10 * 60_000); });
      await flush();
      expect(list).toHaveBeenCalledTimes(3);
      // A card unmounted while not known: its timer goes with it.
      fails = 5;
      act(() => root.unmount());
      root = createRoot(host);
      await act(async () => root.render(<Card />));
      await flush();
      expect(host.querySelector('[data-start-grant-unknown]')).not.toBeNull();
      const before = list.mock.calls.length;
      act(() => root.unmount());
      root = createRoot(host);
      await act(async () => { vi.advanceTimersByTime(10 * 60_000); });
      expect(list.mock.calls.length).toBe(before);
    } finally {
      vi.useRealTimers();
    }
  });
});
