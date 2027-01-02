// @vitest-environment jsdom
import { act } from 'react';
import { SIGN_IN_CARD } from '../net/signIn';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import { forgetGiveSupport, giveAsk, type GiveTask } from '../net/give';
import type { MachineModel } from '../net/view';
import { clearReloadDrafts } from '../net/reloadDrafts';
import { clearInstructions, instructionWaiting, settleInstruction, takeDue } from '../readyAgent/instruction';
import { PRESETS_KEY, bundledPreset, presetStore, rememberedKind } from '../readyAgent/presets';
import { GiveDialog, type GiveApi, type StartForTask } from './GiveTask';
import { ReadyAgentSettings, draftProblem, presetOf } from './ReadyAgentSettings';
import { StartAgent, type KindChoice } from './StartAgent';

// ADR-0096: the Helper (a "ready agent" in code) through the ordinary start window, in the task picker as the default target, the empty
// state that opens "Add an agent", and the person's own presets in Settings.
(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); localStorage.clear(); presetStore.reload(); clearInstructions(); forgetGiveSupport(); giveAsk.cancel(); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); clearReloadDrafts(); clearInstructions(); localStorage.clear(); presetStore.reload(); window.location.hash = ''; });

const render = (node: React.ReactNode) => act(() => root.render(node));
const flush = () => act(async () => { for (let i = 0; i < 5; i++) await Promise.resolve(); });
const click = (el: Element | null | undefined) => { if (!el) throw new Error('missing element'); act(() => { (el as HTMLElement).click(); }); };
const button = (text: string, scope: ParentNode = document) => [...scope.querySelectorAll('button')].find((b) => b.textContent?.trim() === text) as HTMLButtonElement | undefined;
// For a task the project's only folder on the machine is chosen by itself; otherwise the person chooses it.
const useFolder = (scope: ParentNode) => { const b = button('Use this folder', scope); if (b) click(b); };
const typeInto = (el: HTMLInputElement | HTMLTextAreaElement, value: string) => act(() => {
  Object.getOwnPropertyDescriptor(Object.getPrototypeOf(el), 'value')!.set!.call(el, value);
  el.dispatchEvent(new Event('input', { bubbles: true }));
});

const machines: MachineModel[] = [{ id: 'n1', name: 'laptop', os: 'linux', online: true, agentsRunning: 0, lastSeenMs: 0 }];
const projects = [{ node: 'n1', projectId: 'p', label: 'laptop · shop', path: '/w/shop' }];
const model = { id: 'model', label: 'setting-model', values: ['small', 'large'], defaultValue: '' };
const KINDS: KindChoice[] = [
  { kind: 'codex', name: 'Codex', installed: true, level: 2 },
  { kind: 'opencode-acp', name: 'opencode', installed: true, level: 3, settings: [model] },
  { kind: 'wrongstack-acp', name: 'WrongStack', installed: false, level: 3 },
  { kind: 'shell', name: 'Shell', installed: true, level: 1 },
];
const startWindow = () => document.querySelector('[role=dialog][data-start-ready]') as HTMLElement | null;
const chosenKind = () => startWindow()!.querySelector('[role=radiogroup][aria-label="Which agent"] [role=radio][aria-checked="true"]')?.getAttribute('aria-label');

describe('starting Helper', () => {
  type OnStart = Parameters<typeof StartAgent>[0]['onStart'];
  async function open(over: Partial<Parameters<typeof StartAgent>[0]> = {}) {
    const onStart = vi.fn<OnStart>(async () => undefined);
    render(<StartAgent projects={projects} machines={machines} ready={bundledPreset()} loadKinds={async () => KINDS}
      inspect={async (_n, path) => ({ path, projectId: 'p', gitRoot: path, branch: 'main', portable: false })} onStart={onStart} onClose={() => {}} {...over} />);
    await flush();
    useFolder(startWindow()!);
    await flush();
    return onStart;
  }

  it('is the ordinary start window titled Helper, with the first of its kinds the machine has chosen, no terminal offered', async () => {
    const onStart = await open();
    expect(startWindow()!.getAttribute('aria-label')).toBe('Start Helper');
    expect(startWindow()!.querySelector('[data-start-ready-intro]')?.textContent).toContain('asks for your OK like any other agent');
    expect(chosenKind()).toBe('opencode');
    const names = [...startWindow()!.querySelectorAll('[role=radiogroup][aria-label="Which agent"] [role=radio]')].map((r) => r.getAttribute('aria-label'));
    expect(names).not.toContain('Shell');
    expect(startWindow()!.querySelector('[data-ready-terminal]')).toBeNull();
    // Ask before acting stays the default: nothing that skips permissions is part of a preset.
    click(button('Start', startWindow()!));
    await flush();
    expect(onStart).toHaveBeenCalledTimes(1);
    expect(onStart.mock.calls[0]!.slice(2, 7)).toEqual(['opencode-acp', false, false, { ids: [], confirmed: [], settings: [] }, 'chat']);
    expect(rememberedKind('helper', 'n1')).toBe('opencode-acp');
  });

  it('starts the kind last chosen on this machine next time, and says a terminal agent gets no first message', async () => {
    localStorage.setItem('agora.ready-agents.kind.v1', JSON.stringify({ 'helper\u0000n1': 'codex' }));
    await open();
    expect(chosenKind()).toBe('Codex');
    expect(startWindow()!.querySelector('[data-ready-terminal]')?.textContent).toBe("This agent runs in a terminal, so Helper's first message is not sent to it. Type it yourself if you need it.");
  });

  it('takes its folder rule and settings where the kind lists them', async () => {
    const own = { ...bundledPreset()!, id: 'own-1', name: 'Docs', bundled: false, kinds: ['opencode-acp'], folder: 'workspace' as const, settings: [['model', 'large'], ['effort', 'max']] as [string, string][] };
    const onStart = await open({ ready: own });
    expect(startWindow()!.getAttribute('aria-label')).toBe('Start Docs');
    expect((startWindow()!.querySelector('input[type=checkbox]') as HTMLInputElement).checked).toBe(true); // a separate workspace
    click(button('Start', startWindow()!));
    await flush();
    expect(onStart.mock.calls[0]!.slice(3, 6)).toEqual([true, false, { ids: [], confirmed: [], settings: [['model', 'large']] }]);
  });

  it('says the machine has none of its agents, and with none at all offers only "Add an agent"', async () => {
    await open({ loadKinds: async () => [{ kind: 'other', name: 'Other', installed: true, level: 3 }] });
    expect(startWindow()!.querySelector('[data-ready-other]')?.textContent).toBe('None of the agents Helper suggests is on this machine. Choose another one.');
    expect(chosenKind()).toBeUndefined();
    act(() => root.unmount());
    root = createRoot(host);
    const onAddAgent = vi.fn();
    const onStart = vi.fn<OnStart>();
    render(<StartAgent projects={projects} machines={machines} ready={bundledPreset()} onAddAgent={onAddAgent} loadKinds={async () => [{ kind: 'shell', name: 'Shell', installed: true, level: 1 }, { kind: 'codex', name: 'Codex', installed: false, level: 2 }]}
      inspect={async (_n, path) => ({ path, projectId: 'p', gitRoot: path, branch: 'main', portable: false })} onStart={onStart} onClose={() => {}} />);
    await flush();
    const none = startWindow()!.querySelector('[data-ready-none]')!;
    expect(none.textContent).toContain('Helper needs an agent');
    expect(none.textContent).toContain('laptop has no agent installed');
    click(button('Add an agent', none));
    expect(onAddAgent).toHaveBeenCalledTimes(1);
    expect(onStart).not.toHaveBeenCalled();
  });
});

describe('Helper in "Give to an agent"', () => {
  const theTask: GiveTask = { key: 'p/t-1', projectId: 'p', taskId: 't-1', project: 'shop', title: 'Write the release notes' };
  const tile = (id: string, over: Partial<AgentTileModel> = {}): AgentTileModel => ({ id, machineId: 'n1', name: `opencode · ${id.split('/')[1]}`, kind: 'opencode-acp', accent: '#fff', machine: 'laptop', workspace: '/w', state: 'idle', preview: '', projectId: 'p', terminal: false, ...over });
  const give = (agents: AgentTileModel[], launch: StartForTask['launch'], kinds: KindChoice[] = KINDS, send: GiveApi['send'] = async () => ({ ok: true, queued: false })): GiveApi => ({
    agents, online: new Set(['n1']), machines: [{ id: 'n1', name: 'laptop' }], send,
    start: { projects, machines, loadKinds: async () => kinds, inspect: async (_n, path) => ({ path, projectId: 'p', gitRoot: path, branch: 'main', portable: false }), launch },
  });
  const dialog = () => document.querySelector('[data-give-dialog]') as HTMLElement;

  it('is the first entry, a 44 px button, and starts Helper for the task; its first message goes before the confirmation', async () => {
    const launch = vi.fn<StartForTask['launch']>(async () => ({ agentId: 'agent-7' }));
    const send = vi.fn<GiveApi['send']>(async () => ({ ok: true, queued: true }));
    render(<GiveDialog task={theTask} give={give([], launch, KINDS, send)} onClose={() => {}} />);
    await flush();
    const helper = dialog().querySelector('[data-give-helper]') as HTMLButtonElement;
    expect(helper.className).toContain('min-h-11');
    expect(dialog().querySelector('[data-give-start]')!.className).not.toContain('kit-btn--primary');
    click(helper);
    await flush();
    expect(startWindow()!.querySelector('[data-start-for-task]')?.textContent).toBe('For the task “Write the release notes” of shop');
    useFolder(startWindow()!);
    await flush();
    click(button('Start', startWindow()!));
    await flush();
    expect(launch.mock.calls[0]![2]).toBe('opencode-acp');
    expect(instructionWaiting('n1/agent-7')).toBe(true);
    // It shows up, still starting: the picker waits for its first message before it asks to give the task.
    render(<GiveDialog task={theTask} give={give([tile('n1/agent-7', { state: 'unknown' })], launch, KINDS, send)} onClose={() => {}} />);
    expect(dialog().querySelector('[data-give-step="waiting"]')).not.toBeNull();
    expect(dialog().textContent).toContain('Helper has started. It gets its first message as soon as it is ready');
    // Waiting for the person (a sign-in on its machine): the dialog says so.
    render(<GiveDialog task={theTask} give={give([tile('n1/agent-7', { state: 'needs-you' })], launch, KINDS, send)} onClose={() => {}} />);
    expect(dialog().textContent).toContain('Helper needs you first');
    // Between turns: the window sends the first message (App's effect); while that is on its way the confirmation still waits.
    const due = takeDue([tile('n1/agent-7')]);
    expect(due.map((d) => d.text)).toEqual([bundledPreset()!.instruction]);
    render(<GiveDialog task={theTask} give={give([tile('n1/agent-7')], launch, KINDS, send)} onClose={() => {}} />);
    expect(dialog().querySelector('[data-give-step="waiting"]')).not.toBeNull();
    act(() => settleInstruction('n1/agent-7', true));
    expect(dialog().querySelector('[data-give-step="confirm"]')).not.toBeNull();
    expect(send).not.toHaveBeenCalled();
  });

  // t-621 F4: a start the machine keeps for its sign-in closes the dialog, so the sign-in card it brings is in front and usable.
  it('closes for the sign-in card when the machine keeps the start for its sign-in', async () => {
    const launch = vi.fn<StartForTask['launch']>(async () => ({ failure: SIGN_IN_CARD }));
    const onClose = vi.fn();
    render(<GiveDialog task={theTask} give={give([], launch)} onClose={onClose} />);
    await flush();
    click(dialog().querySelector('[data-give-helper]') as HTMLButtonElement);
    await flush();
    useFolder(startWindow()!);
    await flush();
    click(button('Start', startWindow()!));
    await flush();
    expect(launch).toHaveBeenCalledTimes(1);
    expect(onClose).toHaveBeenCalledTimes(1);
    expect(document.body.textContent).not.toContain('did not start');
  });

  it('marks a running agent started as Helper here', async () => {
    localStorage.setItem('agora.ready-agents.started.v1', JSON.stringify(['n1/agent-7']));
    render(<GiveDialog task={theTask} give={give([tile('n1/agent-7'), tile('n1/agent-8')], vi.fn())} onClose={() => {}} />);
    await flush();
    const rows = [...dialog().querySelectorAll('[data-agent-id]')];
    expect(rows[0]!.textContent).toContain('Helper');
    expect(rows[1]!.textContent).not.toContain('Helper');
  });

  it('with no agent on any machine of the project, says so and opens "Add an agent"; nothing starts', async () => {
    const launch = vi.fn<StartForTask['launch']>();
    const onClose = vi.fn();
    render(<GiveDialog task={theTask} give={give([], launch, [{ kind: 'shell', name: 'Shell', installed: true, level: 1 }, { kind: 'codex', name: 'Codex', installed: false, level: 2 }])} onClose={onClose} />);
    await flush();
    const none = dialog().querySelector('[data-give-helper-none]')!;
    expect(none.textContent).toContain('No connected machine that can take this task has an agent installed');
    expect(dialog().querySelector('[data-give-helper]')).toBeNull();
    expect(dialog().querySelector('[data-give-start]')).toBeNull();
    const add = button('Add an agent', none)!;
    expect(add.className).toContain('min-h-11');
    click(add);
    expect(onClose).toHaveBeenCalled();
    expect(window.location.hash).toBe('#/device/agents');
    expect(launch).not.toHaveBeenCalled();
  });
});

describe('Settings → Helper', () => {
  const section = () => host.querySelector('#settings-helper') as HTMLElement;
  it('lists the built-in Helper read only, as the default, with Copy', () => {
    render(<ReadyAgentSettings />);
    const row = section().querySelector('[data-ready-preset="helper"]')!;
    expect(row.textContent).toContain('Helper');
    expect(row.textContent).toContain('Built in');
    expect(row.textContent).toContain('Used for Helper');
    expect(row.textContent).toContain('wrongstack-acp → opencode-acp → claude-code → codex');
    expect(button('Edit', row)).toBeUndefined();
    expect(button('Remove', row)).toBeUndefined();
    expect(button('Copy', row)).toBeDefined();
  });

  // t-19506: a viewer starts no agent, so the helpers are only read, with one line that says why.
  it('offers a viewer nothing to add, copy or choose, and says why', () => {
    render(<ReadyAgentSettings watching />);
    const row = section().querySelector('[data-ready-preset="helper"]')!;
    expect(row.textContent).toContain('Helper');
    expect(section().querySelectorAll('button')).toHaveLength(0);
    expect(section().querySelector('[data-ready-watching]')?.textContent).toBe('You can read the helpers. Only members and the owner of this Agora can start agents.');
  });

  it('closes an open form when the window becomes a viewer\'s', () => {
    render(<ReadyAgentSettings />);
    act(() => button('Copy', section())!.click());
    expect(button('Save', section())).toBeDefined();
    render(<ReadyAgentSettings watching />);
    expect(button('Save', section())).toBeUndefined();
  });

  it('adds one of the person\'s own from the kinds the machines list, uses it for Helper, and removes it', async () => {
    const loadKinds = vi.fn(async () => KINDS);
    render(<ReadyAgentSettings machines={machines} loadKinds={loadKinds} />);
    await flush();
    click(button('Add', section()));
    const form = section().querySelector('[data-ready-editor]') as HTMLFormElement;
    // Nothing chosen yet: it says what is missing and saves nothing.
    click(button('Save', form));
    expect(form.querySelector('[role=alert]')?.textContent).toBe('Give it a name.');
    typeInto(form.querySelector('input')!, 'Docs writer');
    // The kinds offered are the ones the machine listed (never a plain terminal), chosen in order.
    const offered = [...form.querySelectorAll('[data-kind]')].map((b) => b.getAttribute('data-kind'));
    expect(offered).toEqual(expect.arrayContaining(['codex', 'opencode-acp', 'wrongstack-acp']));
    expect(offered).not.toContain('shell');
    click(form.querySelector('[data-kind="opencode-acp"]'));
    click(form.querySelector('[data-kind="codex"]'));
    expect(form.querySelector('[data-kind="opencode-acp"]')!.textContent).toBe('1.opencode');
    expect(form.querySelector('[data-kind="codex"]')!.getAttribute('aria-pressed')).toBe('true');
    typeInto(form.querySelector('textarea')!, 'Write the docs.‮');
    click(button('Save', form));
    const saved = JSON.parse(localStorage.getItem(PRESETS_KEY)!) as { presets: { name: string; kinds: string[]; instruction: string }[]; default: string };
    expect(saved.presets).toEqual([expect.objectContaining({ name: 'Docs writer', kinds: ['opencode-acp', 'codex'], instruction: 'Write the docs.', folder: 'project' })]);
    const id = (saved.presets[0] as unknown as { id: string }).id;
    const row = section().querySelector(`[data-ready-preset="${id}"]`)!;
    click(button('Use for Helper', row));
    expect(presetStore.state().defaultId).toBe(id);
    click(button('Remove', section().querySelector(`[data-ready-preset="${id}"]`)!));
    expect(presetStore.state().presets.map((p) => p.id)).toEqual(['helper']);
    expect(presetStore.state().defaultId).toBe('helper');
  });

  it('checks a draft: a name, an agent, and plain setting values', () => {
    const d = { id: 'own-1', name: 'A', kinds: ['codex'], folder: 'project' as const, model: '', effort: '', instruction: '' };
    expect(draftProblem(d)).toBeUndefined();
    expect(draftProblem({ ...d, kinds: [] })).toBe('ready-problem-kinds');
    expect(draftProblem({ ...d, model: 'two words' })).toBe('ready-problem-setting');
    expect(presetOf({ ...d, model: ' gpt-5 ', effort: 'high' }).settings).toEqual([['model', 'gpt-5'], ['effort', 'high']]);
  });
});

describe('"Add an agent" in Settings → Agents', () => {
  it('lists the agents Helper suggests first, in its order, marked so', async () => {
    const { AgentsSettings } = await import('./AgentsSettings');
    const kinds: KindChoice[] = [
      { kind: 'aider', name: 'Aider', installed: false, level: 2 },
      { kind: 'codex', name: 'Codex', installed: false, level: 2 },
      { kind: 'wrongstack-acp', name: 'WrongStack', installed: false, level: 3 },
      { kind: 'zed', name: 'Zed', installed: true, level: 3 },
    ];
    render(<AgentsSettings machines={machines} loadKinds={async () => kinds} />);
    await flush();
    const add = host.querySelector('.set-kinds-add')!;
    const names = [...add.querySelectorAll('.set-kind__title')].map((n) => n.textContent);
    expect(names).toEqual(['WrongStack', 'Codex', 'Aider']);
    expect(add.querySelector('.set-kind')!.textContent).toContain('Suggested for Helper');
    expect([...add.querySelectorAll('.set-kind')][2]!.textContent).not.toContain('Suggested for Helper');
  });
});

describe('unfinished Helper first message', () => {
  const editor = () => host.querySelector('[data-ready-editor]')!;
  const message = () => editor().querySelector('textarea')!;
  const leave = () => render(null);
  it('separates a new Helper from a copy, and forgets Cancel and Lock', () => {
    render(<ReadyAgentSettings />);
    click(button('Add'));
    typeInto(message(), 'A private first message');
    leave();
    render(<ReadyAgentSettings />);
    click(button('Copy'));
    expect(message().value).not.toBe('A private first message');
    click(button('Cancel'));
    click(button('Add'));
    expect(message().value).toBe('A private first message');
    click(button('Cancel'));
    click(button('Add'));
    expect(message().value).toBe('');
    typeInto(message(), 'Before Lock');
    clearReloadDrafts();
    leave();
    render(<ReadyAgentSettings />);
    click(button('Add'));
    expect(message().value).toBe('');
  });
  it('does not save over a changed Helper and Undo shows the newer first message', () => {
    const own = { ...bundledPreset()!, id: 'own-2', name: 'Docs', bundled: false, instruction: 'Initial' };
    presetStore.set({ ...presetStore.state(), presets: [...presetStore.state().presets, own] });
    render(<ReadyAgentSettings />);
    click(button('Edit'));
    typeInto(message(), 'Mine');
    leave();
    const newer = { ...own, instruction: 'Updated elsewhere' };
    presetStore.set({ ...presetStore.state(), presets: presetStore.state().presets.map(p => p.id === own.id ? newer : p) });
    render(<ReadyAgentSettings />);
    click(button('Edit'));
    expect(message().value).toBe('Mine');
    expect(button('Save', editor())?.disabled).toBe(true);
    click(button('Undo', editor()));
    expect(message().value).toBe('Updated elsewhere');
    expect(button('Save', editor())?.disabled).toBe(false);
    typeInto(message(), 'Final');
    click(button('Save', editor()));
    click(button('Edit'));
    expect(message().value).toBe('Final');
    expect(button('Undo', editor())).toBeUndefined();
  });
});
