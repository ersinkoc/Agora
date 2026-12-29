// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { demoMachines, demoPauseActions } from '../fixtures';
import { demoHubRelease } from '../demoUpdate';
import { setLanguage, t } from '../i18n';
import type { AgentTileModel } from '../model';
import { AGENTS_PAUSE_CAPABILITY } from '../net/agentsPause';
import { machineHealth } from '../net/machineHealth';
import { setAutoTakeoverHost } from '../net/autoTakeover';
import { setHubRelease } from '../net/hubRelease';
import { NODE_RESTART_CAPABILITY } from '../net/nodeRestart';
import type { UpdateActions } from '../net/nodeUpdate';
import type { MachineModel } from '../net/view';
import { NetworkView } from '../components/NetworkView';
import { MachinesList } from './MachinesList';
import { MachineDisclosureProvider } from './machineDisclosure';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
const now = 1_700_000_000_000;
const machine: MachineModel = { id: 'm/1', name: 'Laptop', os: 'linux', online: true, agentsRunning: 0, lastSeenMs: now - 4000 };
let host: HTMLDivElement;
let root: Root;
beforeEach(() => {
  setLanguage('en');
  host = document.createElement('div'); document.body.append(host); root = createRoot(host);
});
afterEach(() => { act(() => root.unmount()); window.getSelection()?.removeAllRanges(); setAutoTakeoverHost(undefined); setHubRelease(undefined); host.remove(); });
const list = (machines: readonly MachineModel[], fleet: readonly AgentTileModel[] = []) => <MachinesList
  machines={machines} fleet={fleet} health={machineHealth(machines, new Map())} now={now} live />;
const agent = (n: number): AgentTileModel => ({
  id: `agent-${n}`, name: `Agent ${n}`, accent: 'var(--agent-slate)', machineId: machine.id, machine: machine.name,
  workspace: `folder-${n}`, project: `Project ${n}`, projectId: `p/${n}`, state: 'idle', preview: '',
});

it('restores disclosure across a visit elsewhere and keeps closing or choosing another row explicit', () => {
  const machines = [machine, { ...machine, id: 'other', name: 'Other' }];
  const show = (away = false) => act(() => root.render(<MachineDisclosureProvider>{away ? <p>Machine page</p> : list(machines)}</MachineDisclosureProvider>));
  const toggles = () => [...host.querySelectorAll<HTMLButtonElement>('.machine-list__toggle')];
  show();
  act(() => toggles()[0]!.click());
  expect(toggles()[0]!.getAttribute('aria-expanded')).toBe('true');
  show(true); show();
  expect(toggles()[0]!.getAttribute('aria-expanded')).toBe('true');
  act(() => toggles()[1]!.click());
  show(true); show();
  expect(toggles().map(toggle => toggle.getAttribute('aria-expanded'))).toEqual(['false', 'true']);
  act(() => toggles()[1]!.click());
  show(true); show();
  expect(host.querySelector('[data-machine-inline]')).toBeNull();
  act(() => toggles()[0]!.click());
  act(() => root.render(<p>Window closed</p>));
  show();
  expect(host.querySelector('[data-machine-inline]')).toBeNull();
});

it('keeps the existing controls and machine page link while its held update changes to the running release', () => {
  const m = { ...machine, build: '0.3.109', update: { version: '0.3.110', stage: 'downloading', code: '', atMs: now } };
  act(() => root.render(list([m])));
  expect(host.querySelector('[data-machine-update]')?.getAttribute('role')).toBe('status');
  expect(host.querySelector('[data-machine-update=working]')?.textContent).toContain('0.3.110');
  const toggle = host.querySelector('.machine-list__toggle');
  const link = host.querySelector('[data-machine-page]');
  const buttons = [...host.querySelectorAll('button')];
  act(() => root.render(list([{ ...m, build: '0.3.110' }])));
  expect(host.querySelector('[data-machine-update=done] [data-machine-update-words]')?.textContent).toBe(t('machine-update-done', { version: '0.3.110' }));
  expect(host.querySelector('[data-machine-update=done] .sr-only')?.textContent).toContain(machine.name);
  expect(host.querySelector('.machine-list__toggle')).toBe(toggle);
  expect(host.querySelector('[data-machine-page]')).toBe(link);
  expect([...host.querySelectorAll('button')]).toEqual(buttons);
});

it('keeps an opened offline row visible after the list returns, without reopening a group the person folded', () => {
  const m = { ...machine, online: false };
  const show = (away = false) => act(() => root.render(<MachineDisclosureProvider>{away ? <p>Machine page</p> : list([m])}</MachineDisclosureProvider>));
  show();
  const group = () => host.querySelector<HTMLButtonElement>('[data-health-group=offline] .ide-group__head button')!;
  expect(group().getAttribute('aria-expanded')).toBe('false');
  act(() => group().click());
  act(() => host.querySelector<HTMLButtonElement>('.machine-list__toggle')!.click());
  show(true); show();
  expect(group().getAttribute('aria-expanded')).toBe('true');
  expect(host.querySelector('[data-machine-inline]')).not.toBeNull();
  act(() => group().click());
  show(true); show();
  expect(group().getAttribute('aria-expanded')).toBe('false');
  expect(host.querySelector('[data-machine-page]')).toBeNull();
});

it('keeps simultaneous machines\' progress, completion and refusal separate', () => {
  const update = { version: '0.3.110', stage: 'downloading', code: '', atMs: now };
  const machines = [
    { ...machine, id: 'one', name: 'One', build: '0.3.109', update },
    { ...machine, id: 'two', name: 'Two', build: '0.3.109', update: { ...update, stage: 'verifying' } },
    { ...machine, id: 'three', name: 'Three', build: '0.3.110', update },
    { ...machine, id: 'four', name: 'Four', build: '0.3.110', update: { ...update, stage: 'refused', code: 'update.signature' } },
  ];
  const status = (id: string) => host.querySelector(`[data-machine-health-row=${id}] [data-machine-update]`)!;
  act(() => root.render(list(machines)));
  expect(machines.map(m => status(m.id).getAttribute('data-machine-update'))).toEqual(['working', 'working', 'done', 'failed']);
  for (const m of machines) expect(status(m.id).querySelector('.sr-only')?.textContent).toContain(m.name);
  const checking = status('two');
  act(() => root.render(list(machines.map(m => m.id === 'one' ? { ...m, build: '0.3.110' } : m))));
  expect(machines.map(m => status(m.id).getAttribute('data-machine-update'))).toEqual(['done', 'working', 'done', 'failed']);
  expect(status('two')).toBe(checking);
  expect(status('two').textContent).toContain('Checking');
  expect(status('four').textContent).toContain(t('machine-update-err-signature'));
});

it('keeps the name as a full-page link and disclosure as a separate keyboard control', () => {
  act(() => root.render(list([machine])));
  const toggle = host.querySelector<HTMLButtonElement>('.machine-list__toggle')!;
  const name = host.querySelector<HTMLAnchorElement>('[data-machine-page]')!;
  expect(toggle.hasAttribute('aria-controls')).toBe(false);
  expect(name.getAttribute('href')).toBe('#/machines/m%2F1');
  expect(toggle.contains(name)).toBe(false);
  toggle.focus(); expect(document.activeElement).toBe(toggle);
  name.focus(); expect(document.activeElement).toBe(name);
  expect(host.querySelector('[data-machine-inline]')).toBeNull();
  act(() => toggle.click());
  expect(toggle.getAttribute('aria-controls')).toBe(host.querySelector('[data-machine-inline]')?.id);
  expect(toggle.getAttribute('aria-expanded')).toBe('true');
  expect(host.querySelector('[data-machine-inline]')?.id).toBe(toggle.getAttribute('aria-controls'));
  expect(host.querySelector('.machine-list__all-agents')?.getAttribute('href')).toBe(name.getAttribute('href'));
  act(() => toggle.click());
  expect(host.querySelector('[data-machine-inline]')).toBeNull();
});

it('keeps all projects reachable through +N and gives both visible projects the same icon', () => {
  act(() => root.render(list([machine], [0, 1, 2, 3, 4].map(agent))));
  const row = host.querySelector('.machine-list__projects')!;
  expect([...row.querySelectorAll('a')].map(a => a.getAttribute('href'))).toEqual(['#/projects/p%2F0', '#/projects/p%2F1']);
  expect(row.querySelectorAll('.machine-list__project > svg')).toHaveLength(2);
  const more = row.querySelector<HTMLButtonElement>('button')!;
  expect(more.textContent).toBe('+3');
  act(() => more.click());
  expect(host.querySelectorAll('.machine-list__all-projects a')).toHaveLength(5);
});

it('keeps the offline heading and its fold, and missing figures are words rather than zero bars', () => {
  act(() => root.render(list([{ ...machine, online: false }])));
  const fold = host.querySelector<HTMLButtonElement>('[data-health-group=offline] .ide-group__head button')!;
  expect(fold.getAttribute('aria-expanded')).toBe('false');
  act(() => fold.click());
  expect(host.querySelector('[data-machine-page]')?.textContent).toBe('Laptop');
  expect(host.querySelector('.machine-list__meter-tip')?.textContent).toBe(t('usage-machine-none'));
  expect(host.querySelector('.machine-meter__bar')).toBeNull();
  const facts = host.querySelector('.machine-list__facts')!;
  expect(document.getElementById(facts.getAttribute('aria-describedby')!)?.textContent).toBe(t('network-last-seen', { when: '4 seconds ago' }));
  expect(host.querySelector('.machine-list__brief-time')?.textContent).toBe('4 sec ago');
  expect(host.querySelector('.machine-list__facts .sr-only')?.textContent).toContain(t('network-last-seen', { when: '4 seconds ago' }));
});

it('lets facts and figures open the inline row while agent and project links stay independent', () => {
  act(() => root.render(list([machine], [agent(0)])));
  act(() => host.querySelector<HTMLElement>('.machine-list__facts')!.click());
  expect(host.querySelector('[data-machine-inline]')).not.toBeNull();
  act(() => host.querySelector<HTMLElement>('.machine-list__figures')!.click());
  expect(host.querySelector('[data-machine-inline]')).toBeNull();
  act(() => host.querySelector<HTMLAnchorElement>('.machine-list__projects a')!.click());
  expect(host.querySelector('[data-machine-inline]')).toBeNull();
});

it('omits only a sole fine heading and keeps a sole attention heading visible', () => {
  const figures = { ...(demoMachines[0] as MachineModel).machine!, atMs: now };
  act(() => root.render(list([{ ...machine, machine: figures }])));
  expect(host.querySelector('[data-health-group=fine] .ide-group__head')).toBeNull();
  expect(host.querySelector('[data-machine-page]')).not.toBeNull();
  act(() => root.render(list([{ ...machine, machine: { ...figures, disks: (figures.disks ?? []).map(d => ({ ...d, free: 0 })) } }])));
  expect(host.querySelector('[data-health-group=attention] .ide-group__head')).not.toBeNull();
  expect(host.querySelector('[data-machine-page]')).not.toBeNull();
});

it('keeps the row closed after selecting its fact text, then allows a normal click', () => {
  act(() => root.render(list([machine])));
  const facts = host.querySelector<HTMLElement>('.machine-list__facts')!;
  const range = document.createRange(); range.selectNodeContents(facts.querySelector('.machine-list__brief')!);
  window.getSelection()!.addRange(range);
  expect(window.getSelection()!.toString()).not.toBe('');
  act(() => facts.click());
  expect(host.querySelector('[data-machine-inline]')).toBeNull();
  window.getSelection()!.removeAllRanges();
  act(() => facts.click());
  expect(host.querySelector('[data-machine-inline]')).not.toBeNull();
});

it('keeps the existing release notice and automatic takeover strip before the All list', () => {
  const release = demoHubRelease('ready');
  setHubRelease(release.access, release.view);
  const set = vi.fn(async () => undefined);
  setAutoTakeoverHost({ access: { set } });
  const machines = [machine, { ...machine, id: 'm2' }].map(m => ({ ...m, takeOver: { allowed: true, serial: 1, signer: 'test' } }));
  act(() => root.render(<NetworkView machines={machines} agents={[]} hubName="hub" now={now} owner fleetLines
    list={{ head: () => <header data-fleet-head />, body: controls => <MachinesList machines={machines} fleet={[]}
      health={machineHealth(machines, new Map())} now={now} live controls={controls} /> }} />));
  const header = host.querySelector('[data-fleet-head]')!;
  const notice = host.querySelector('[data-release=ready]')!;
  const takeover = host.querySelector('[data-auto-takeover=off]')!;
  const rows = host.querySelector('[data-machine-list]')!;
  expect(notice.closest('.machines--lines')).not.toBeNull();
  expect(header.closest('.machines--lines')).toBeNull();
  expect(rows.closest('.machines--lines')).toBeNull();
  expect(header.compareDocumentPosition(notice) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  expect(notice.compareDocumentPosition(takeover) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  expect(takeover.compareDocumentPosition(rows) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  expect(set).not.toHaveBeenCalled();
});

it('uses shell navigation for ordinary machine links and retains modified native link actions', () => {
  const open = vi.fn();
  const fleet = [1, 2, 3, 4, 5].map(agent);
  act(() => root.render(<MachinesList machines={[machine]} fleet={fleet} health={machineHealth([machine], new Map())}
    now={now} live onOpenMachine={open} />));
  const name = host.querySelector<HTMLAnchorElement>('[data-machine-page]')!;
  expect(name.getAttribute('href')).toBe('#/machines/m%2F1');
  for (const modifier of [{ ctrlKey: true }, { metaKey: true }, { shiftKey: true }, { altKey: true }, { button: 1 }]) {
    const event = new MouseEvent('click', { bubbles: true, cancelable: true, ...modifier });
    act(() => name.dispatchEvent(event));
    expect(event.defaultPrevented).toBe(false);
  }
  expect(open).not.toHaveBeenCalled();
  const event = new MouseEvent('click', { bubbles: true, cancelable: true });
  act(() => name.dispatchEvent(event));
  expect(event.defaultPrevented).toBe(true);
  act(() => host.querySelector<HTMLAnchorElement>('.machine-list__agents .machine-list__more')!.click());
  act(() => host.querySelector<HTMLButtonElement>('.machine-list__toggle')!.click());
  act(() => host.querySelector<HTMLAnchorElement>('.machine-list__all-agents')!.click());
  expect(open.mock.calls).toEqual([[machine.id], [machine.id], [machine.id]]);
});

it('opens the existing questions without sending an action or re-reading grants/releases on disclosure', async () => {
  const target = 'x86_64-unknown-linux-gnu';
  const m: MachineModel = { ...machine, id: 'm1', build: '0.3.49', takesUpdates: true, releaseTarget: target, updateChannel: 'stable', capabilities: [NODE_RESTART_CAPABILITY, AGENTS_PAUSE_CAPABILITY] };
  const machines = [m, { ...m, id: 'm2', name: 'Other' }];
  const releases = vi.fn(async () => ({ hubVersion: '0.3.50', releases: [{
    version: '0.3.50', channel: 'stable', manifest: new TextEncoder().encode('{"version":"0.3.50"}'),
    targets: [{ target, file: 'agora-linux', size: 3, sha256: 'a'.repeat(64) }],
  }] }));
  const update = vi.fn(async () => {});
  const restart = vi.fn(async () => {});
  const start = vi.fn();
  const terminal = vi.fn();
  const heldGrants = vi.fn(async () => []);
  const preview = vi.fn(demoPauseActions.preview);
  const updates: UpdateActions = { releases, update };
  act(() => root.render(<NetworkView machines={machines} agents={[]} hubName="hub" now={now} owner fleetLines updates={updates}
    onStart={start} onNewTerminal={terminal}
    restart={restart} heldGrants={heldGrants} revokeHeld={async () => {}} pauses={{ ...demoPauseActions, preview }}
    list={{ head: action => <header>{action}<button>Add machine</button></header>, body: controls => <MachinesList machines={machines} fleet={[]}
      health={machineHealth(machines, new Map())} now={now} live controls={controls} /> }} />));
  await vi.waitFor(() => expect(host.querySelector('header')?.textContent).toContain(t('fleet-update-open')));
  expect(releases).toHaveBeenCalledTimes(1);
  act(() => host.querySelector<HTMLButtonElement>('[data-machine-health-row=m1] [data-machine-list-start]')!.click());
  expect(start).toHaveBeenCalledExactlyOnceWith('m1');
  act(() => host.querySelector<HTMLButtonElement>('[data-machine-health-row=m1] .machine-list__toggle')!.click());
  expect(releases).toHaveBeenCalledTimes(1);
  expect(heldGrants).not.toHaveBeenCalled();
  expect(preview).not.toHaveBeenCalled();
  const buttons = [...host.querySelectorAll<HTMLButtonElement>('[data-machine-inline] .machine-list__commands button')];
  expect(buttons.map(b => b.textContent)).toEqual([
    t('machine-new-terminal'), t('machine-update-menu', { version: '0.3.50' }), t('pause-menu'), t('machine-restart-menu'),
  ]);
  act(() => buttons[0]!.click());
  expect(terminal).toHaveBeenCalledExactlyOnceWith('m1');
  for (const [opener, action] of [[buttons[1]!, update], [buttons[3]!, restart]] as const) {
    opener.focus(); act(() => opener.click());
    const dialog = document.querySelector<HTMLElement>('[role=alertdialog]')!;
    expect(dialog).not.toBeNull(); expect(action).not.toHaveBeenCalled();
    expect(document.activeElement).toBe(dialog.querySelector('[data-keep]'));
    act(() => dialog.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })));
    await vi.waitFor(() => expect(document.activeElement).toBe(opener));
  }
  // Agent-36's header regression: exactly one existing fleet action, one press, the same question.
  const fleetButton = host.querySelector<HTMLButtonElement>('header button')!;
  expect(fleetButton.textContent).toBe(t('fleet-update-open'));
  expect([...host.querySelectorAll('button')].filter(button => button.textContent === t('fleet-update-open'))).toHaveLength(1);
  expect(host.querySelector('.machines__head button')).toBeNull();
  fleetButton.focus(); act(() => fleetButton.click());
  const fleetQuestion = document.querySelector<HTMLElement>('[role=alertdialog], [role=dialog]')!;
  expect(fleetQuestion).not.toBeNull(); expect(update).not.toHaveBeenCalled();
  act(() => fleetQuestion.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })));
  await vi.waitFor(() => expect(document.activeElement).toBe(fleetButton));
});


it('keeps the machine online word when only this window loses the hub', () => {
  act(() => root.render(<MachinesList machines={[machine]} fleet={[]} health={machineHealth([machine], new Map())}
    now={now} live={false} />));
  act(() => host.querySelector<HTMLButtonElement>('.machine-list__toggle')!.click());
  const connection = [...host.querySelectorAll('.machine-list__fact')].find(row => row.firstElementChild?.textContent === t('machine-list-link'))!;
  expect(host.querySelector('[data-health-stale]')).not.toBeNull();
  expect(connection.lastElementChild?.textContent).toBe(t('machine-online'));
});

it('uses decorative faces for a coarse pointer and retains the complete agents door', () => {
  const previous = window.matchMedia;
  window.matchMedia = ((query: string) => ({ matches: query === '(pointer: coarse)', media: query,
    addEventListener() {}, removeEventListener() {} })) as never;
  try {
    const open = vi.fn();
    const fleet = [1, 2, 3, 4, 5].map(agent);
    act(() => root.render(<MachinesList machines={[machine]} fleet={fleet} health={machineHealth([machine], new Map())}
      now={now} live onOpenMachine={open} />));
    const faces = host.querySelector('[data-coarse]')!;
    expect(faces).not.toBeNull();
    expect(faces.querySelector('a, button')).toBeNull();
    expect(faces.querySelectorAll(':scope > [aria-hidden]')).toHaveLength(4);
    act(() => host.querySelector<HTMLButtonElement>('.machine-list__toggle')!.click());
    const all = host.querySelector<HTMLAnchorElement>('.machine-list__all-agents')!;
    expect(all.getAttribute('href')).toBe('#/machines/m%2F1');
    act(() => all.click());
    expect(open).toHaveBeenCalledExactlyOnceWith(machine.id);
  } finally { window.matchMedia = previous; }
});
