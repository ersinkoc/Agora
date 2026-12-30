// @vitest-environment jsdom
// ADR-0210 in the window: the dialog says who pauses and what is lost, and sends only on Pause; the panel follows the pause, asks once
// more before it stops agents that still work, and offers Resume all.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { agora } from '../gen/agora';
import { endedWithError } from '../model';
import { shownState } from './StateBadge';
import { setLanguage, t } from '../i18n';
import type { AgentTileModel } from '../model';
import { AFTER_GO_ON, AFTER_WAIT, AGENTS_PAUSE_CAPABILITY, CHANGE_CANCEL, CHANGE_STOP_NOW, CHANGE_WAIT_LONGER, type PauseV } from '../net/agentsPause';
import { CommandError } from '../net/live';
import type { MachineModel } from '../net/view';
import { NetworkView } from './NetworkView';
import { isolated } from './pairChoice';
import { minutesLeft, PauseAccess, PauseAgentsDialog, PausePanel, ProjectPauses, type PauseActions, type PauseChoice } from './PauseAgents';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const machine: MachineModel = { id: 'studio', name: 'Studio', os: 'windows', online: true, agentsRunning: 2, lastSeenMs: 0, capabilities: [AGENTS_PAUSE_CAPABILITY] };
const button = (text: string) => [...document.querySelectorAll('button')].find((b) => b.textContent === text);
const press = (text: string) => act(async () => { button(text)?.click(); });
const text = () => document.body.textContent ?? '';
const actions = (over: Partial<PauseActions> = {}): PauseActions => ({
  preview: async () => ({ rows: [{ agentId: 'agent-1', canContinue: true, jobs: 2 }, { agentId: 'agent-2', terminal: true }, { agentId: 'agent-3' }], startsByItself: true, afterRestart: AFTER_WAIT }),
  pause: vi.fn(async () => undefined), change: vi.fn(async () => undefined), resume: vi.fn(async () => undefined), ...over,
});
// The dialog is loaded when it is asked for.
beforeEach(async () => { await import('./PauseAgentsDialog'); });
const dialog = async (a: PauseActions, m = machine, project?: { id: string; name: string }) => {
  const onClose = vi.fn();
  await act(async () => root.render(<PauseAgentsDialog machine={m} agents={[]} actions={a} project={project} onClose={onClose} />));
  return onClose;
};
const pause = (over: Partial<PauseV> = {}): PauseV => ({ id: 'p-1', projectId: '', phase: 'waiting', endsAtMs: 125_000, goOn: false, askedBy: '',
  rows: [{ agentId: 'studio/agent-1', state: 'ready', code: '' }, { agentId: 'studio/agent-2', state: 'wrapping-up', code: '' }], ...over });
const panel = (p: PauseV, a: PauseActions | undefined = actions()) =>
  act(() => root.render(<PausePanel machine={machine} pause={p} agents={[]} now={0} actions={a} />));

it('says who pauses and what is lost, and sends the person\'s choice once', async () => {
  const sent: PauseChoice[] = [];
  const a = actions({ pause: async (_, choice) => { sent.push(choice); } });
  const closed = await dialog(a);
  expect(document.querySelectorAll('[data-pause-who]')).toHaveLength(3);
  for (const line of [t('pause-who-jobs', { count: 2 }), t('pause-who-terminal'), t('pause-who-again')]) expect(text()).toContain(line);
  expect(document.querySelector('[data-pause-windows]')).toBeNull();
  await act(async () => { document.querySelector<HTMLInputElement>('[data-pause-go-on]')?.click(); });
  expect(document.querySelector('[data-pause-windows]')?.textContent).toBe(t('pause-go-on-windows'));
  expect(sent).toEqual([]);
  await press('Pause');
  expect(sent).toEqual([{ projectId: '', message: t('pause-message-default'), offMessage: t('pause-off-message'), waitMs: 300_000, afterRestart: AFTER_GO_ON, saveSetting: false }]);
  expect(closed).toHaveBeenCalledOnce();
});

it('names the person who asked for the pause, and says nothing when nobody is known', () => {
  panel(pause({ askedBy: 'Eda' }));
  expect(document.querySelector('[data-pause-asked-by]')?.textContent).toBe(t('pause-asked-by', { name: isolated('Eda') }));
  panel(pause());
  expect(document.querySelector('[data-pause-asked-by]')).toBeNull();
});

it('offers no "go on" the machine refuses, and nothing to press where no agent runs', async () => {
  await dialog(actions({ preview: async () => ({ rows: [{ agentId: 'a', canContinue: true }], goOnRefused: 'policy', afterRestart: AFTER_GO_ON }) }));
  const box = document.querySelector<HTMLInputElement>('[data-pause-go-on]');
  expect([box?.checked, box?.disabled]).toEqual([false, true]);
  expect(text()).toContain(t('pause-go-on-policy'));
  expect(document.querySelector('[data-pause-no-start]')).not.toBeNull();
  act(() => root.render(null));
  await dialog(actions({ preview: async (): Promise<agora.v1.AgentsPausePreviewResult.$Properties> => ({}) }));
  expect(document.querySelector('[data-pause-none]')).not.toBeNull();
  expect(button('Pause')).toBeUndefined();
});

it('keeps the machine\'s setting out of one project\'s pause', async () => {
  await dialog(actions(), machine, { id: 'p1', name: 'Shop' });
  expect(text()).not.toContain(t('pause-keep-setting'));
  act(() => root.render(null));
  await dialog(actions());
  expect(text()).toContain(t('pause-keep-setting'));
});

it('stays open with the reason when the machine refuses', async () => {
  const closed = await dialog(actions({ pause: async () => { throw new CommandError('agent.pause_open'); } }));
  await press('Pause');
  expect(document.querySelector('[role=alert]')?.textContent).toContain(t('pause-not-done'));
  expect(closed).not.toHaveBeenCalled();
  expect(button('Pause')?.disabled).toBe(false);
});

it('counts the time, asks once more before a stop, and waits longer or cancels at once', async () => {
  const a = actions();
  panel(pause(), a);
  expect(text()).toContain(t('pause-title-waiting', { minutes: 3 }));
  await press('Stop now');
  expect(a.change).not.toHaveBeenCalled();
  await press('Stop them');
  expect(a.change).toHaveBeenLastCalledWith('studio', 'p-1', CHANGE_STOP_NOW);
  panel(pause({ phase: 'asking' }), a);
  expect(text()).toContain(t('pause-title-asking', { count: 1 }));
  await press('Wait 5 more minutes');
  expect(a.change).toHaveBeenLastCalledWith('studio', 'p-1', CHANGE_WAIT_LONGER);
  await press('Cancel the pause');
  expect(a.change).toHaveBeenLastCalledWith('studio', 'p-1', CHANGE_CANCEL);
  panel(pause({ phase: 'stopping' }), a);
  expect(document.querySelectorAll('button')).toHaveLength(0);
});

it('says the machine can be restarted only when every agent is stopped, and resumes them', async () => {
  const a = actions();
  const rows: PauseV['rows'] = [{ agentId: 'studio/agent-1', state: 'paused', code: '' }, { agentId: 'studio/agent-2', state: 'paused', code: 'agent.kind_unknown' }];
  panel(pause({ phase: 'paused', rows }), a);
  expect(document.querySelector('[data-pause-restart-now]')).not.toBeNull();
  await press('Resume all');
  expect(a.resume).toHaveBeenCalledWith('studio', 'p-1', '');
  panel(pause({ phase: 'paused', rows: [{ agentId: 'studio/agent-1', state: 'paused', code: '' }, { agentId: 'studio/agent-2', state: 'not-stopped', code: '' }] }), a);
  expect(document.querySelector('[data-pause-restart-now]')).toBeNull();
  expect(text()).toContain(t('pause-some-run'));
});

it('is only looked at by a window that may not act', () => {
  act(() => root.render(<PausePanel machine={machine} pause={pause()} agents={[]} now={0} />));
  expect(document.querySelectorAll('[data-pause-row]')).toHaveLength(2);
  expect(document.querySelectorAll('button')).toHaveLength(0);
});

it('is on a machine\'s page only where the machine takes it', () => {
  const page = (m: MachineModel) => act(() => root.render(<NetworkView machines={[m]} agents={[]} hubName="h" focus="studio" part="updates" owner pauses={actions()} />));
  page(machine);
  expect(button(t('pause-menu'))).toBeDefined();
  page({ ...machine, capabilities: [] });
  expect(button(t('pause-menu'))).toBeUndefined();
  page({ ...machine, pauses: [pause()] });
  expect(document.querySelector('[data-agents-pause=waiting]')).not.toBeNull();
  // Too old for it: said where the update is; not said while what the machine can do is not known.
  page({ ...machine, capabilities: [] });
  expect(document.querySelector('[data-pause-too-old]')?.textContent).toBe('Update this machine first to pause its agents.');
  page({ ...machine, capabilities: undefined });
  expect(document.querySelector('[data-pause-too-old]')).toBeNull();
  page(machine);
  expect(document.querySelector('[data-pause-too-old]')).toBeNull();
});

it('leaves the whole machine to its owner: a member may only act on a pause of a project', () => {
  const page = (owner: boolean, m: MachineModel) => act(() => root.render(<NetworkView machines={[m]} agents={[]} hubName="h" focus="studio" part="updates" owner={owner} pauses={actions()} />));
  page(false, machine);
  expect(button(t('pause-menu'))).toBeUndefined();
  page(false, { ...machine, capabilities: [] });
  expect(document.querySelector('[data-pause-too-old]')).toBeNull();
  const acts = () => document.querySelectorAll('[data-agents-pause] button').length;
  for (const phase of ['waiting', 'asking', 'paused'] as const) {
    const rows: PauseV['rows'] = [{ agentId: 'studio/agent-1', state: phase === 'paused' ? 'paused' : 'wrapping-up', code: '' }];
    page(false, { ...machine, pauses: [pause({ phase, rows })] });
    expect(document.querySelector(`[data-agents-pause=${phase}]`)).not.toBeNull();
    expect(acts()).toBe(0);
    page(false, { ...machine, pauses: [pause({ phase, rows, projectId: 'p1' })] });
    expect(acts()).toBeGreaterThan(0);
    page(true, { ...machine, pauses: [pause({ phase, rows })] });
    expect(acts()).toBeGreaterThan(0);
  }
});

it('shows no more minutes than the longest wait when the machine\'s clock is ahead', () => {
  expect(minutesLeft(4 * 60_000, 0)).toBe(4);
  expect(minutesLeft(0, 5 * 60_000)).toBe(1);
  expect(minutesLeft(500 * 60_000, 0)).toBe(120);
});

it('pauses one project on each machine where it has agents, and shows only its own pauses', async () => {
  const agent = (id: string, machineId: string, projectId: string): AgentTileModel => ({ id, name: id, accent: '', machine: machineId, machineId, workspace: 'w', state: 'working', preview: '', projectId });
  const agents = [agent('studio/a', 'studio', 'p1'), agent('laptop/b', 'laptop', 'p2'), agent('old/c', 'old', 'p1')];
  const machines = [machine, { ...machine, id: 'laptop', name: 'Laptop' }, { ...machine, id: 'old', name: 'Old', capabilities: [] }];
  const asked: string[] = [];
  const a = actions({ preview: async (node, project) => { asked.push(`${node} ${project}`); return { rows: [{ agentId: 'a', canContinue: true }] }; } });
  const show = (list: readonly MachineModel[]) => act(() => root.render(
    <PauseAccess.Provider value={{ machines: list, live: true, actions: a }}><ProjectPauses project="p1" name="Shop" agents={agents} now={0} /></PauseAccess.Provider>));
  show(machines);
  const offered = () => [...document.querySelectorAll('[data-pause-project]')].map((b) => b.getAttribute('data-pause-project'));
  expect(offered()).toEqual(['studio']);
  await act(async () => { document.querySelector<HTMLElement>('[data-pause-project=studio]')?.click(); });
  expect(asked).toEqual(['studio p1']);
  await press('Cancel');
  const [studio, ...rest] = machines;
  show([{ ...machine, ...studio, pauses: [pause({ projectId: 'p1' }), pause({ id: 'all' }), pause({ id: 'other', projectId: 'p2' })] }, ...rest]);
  expect(document.querySelectorAll('[data-agents-pause]')).toHaveLength(1);
  expect(offered()).toEqual([]);
});

it('says Paused in the lists for an agent a pause stopped, whatever code its end had', () => {
  const agent = { state: 'finished' as const, closed: true, exitCode: 1, paused: true };
  expect(shownState(agent)).toEqual({ state: 'idle', word: 'Paused' });
  expect(endedWithError(agent)).toBe(false);
  expect(endedWithError({ ...agent, paused: false })).toBe(true);
  expect(shownState({ ...agent, closed: false }).word).toBeUndefined();
});

it.each(['escape', 'cancel', 'removed', 'pointer'])('returns keyboard focus after dismissing Stop now (%s)', async mode => {
  const a = actions();
  panel(pause(), a);
  const from = button(t('pause-stop-now'))!;
  from.focus();
  act(() => { from.dispatchEvent(new MouseEvent('click', { bubbles: true, detail: mode === 'pointer' ? 1 : 0 })); });
  const keep = button(t('pause-stop-keep'))!;
  expect(keep).toBeTruthy();
  if (mode === 'removed') panel(pause({ phase: 'asking' }), a);
  if (mode === 'escape') {
    act(() => { document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })); });
  } else await press(t('pause-stop-keep'));
  await act(async () => { await new Promise(resolve => setTimeout(resolve, 0)); });
  expect(document.querySelector('[role=dialog]')).toBeNull();
  expect(a.change).not.toHaveBeenCalled();
  if (mode === 'pointer') expect(document.activeElement).not.toBe(from);
  else expect(document.activeElement === (mode === 'removed' ? host.querySelector('[data-agents-pause]') : from)).toBe(true);
});
