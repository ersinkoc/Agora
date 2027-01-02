// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { DirectoryListing } from '../net/directory';
import { CommandError } from '../net/live';
import type { MachineModel } from '../net/view';
import { StartAgent, refusalWords, type KindChoice } from './StartAgent';
import { missingNote } from './startChoice';
import { MemberStartTrust } from './TrustHint';

// The start window with the widget kit (redesign PR 10): agent cards, the machine as a segmented control, "How it acts" with its red risk
// state and its confirmation (ADR-0059), the not-installed note only for the chosen kind (finding L9), and the name preview.
(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); localStorage.clear(); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const machines: MachineModel[] = [
  { id: 'n1', name: 'laptop', os: 'linux', online: true, agentsRunning: 0, lastSeenMs: 0 },
  { id: 'n2', name: 'mini', os: 'macos', online: true, agentsRunning: 0, lastSeenMs: 0 },
  { id: 'n3', name: 'box', os: 'plan9', online: true, agentsRunning: 0, lastSeenMs: 0 },
];
const skip = { id: 'skip-permissions', label: 'option-skip-permissions', skipsPermissions: true };
const KINDS: KindChoice[] = [
  { kind: 'codex', name: 'Codex', installed: true, level: 2, options: [skip] },
  { kind: 'gemini', name: 'Gemini CLI', installed: false, level: 2, program: 'gemini' },
  { kind: 'claude', name: 'Claude Code', installed: true, level: 3 },
  { kind: 'old', name: 'Old agent', installed: false },
];
type OnStart = Parameters<typeof StartAgent>[0]['onStart'];

const flush = () => act(async () => { await Promise.resolve(); await Promise.resolve(); });
const win = () => document.querySelector('[role=dialog][aria-label="Start an agent"]') as HTMLElement;
const button = (text: string) => [...win().querySelectorAll('button')].find((b) => b.textContent?.trim() === text) as HTMLButtonElement | undefined;
const click = (el: Element | null | undefined) => { if (!el) throw new Error('missing element'); act(() => { (el as HTMLElement).click(); }); };
const key = (el: Element, k: string) => act(() => { el.dispatchEvent(new KeyboardEvent('keydown', { key: k, bubbles: true })); });
const group = (name: string) => win().querySelector(`[role=radiogroup][aria-label="${name}"]`) as HTMLElement;
const radios = (name: string) => [...group(name).querySelectorAll<HTMLButtonElement>('[role=radio]')];
const checked = (name: string) => radios(name).find((r) => r.getAttribute('aria-checked') === 'true');
const tab = (value: string) => win().querySelector<HTMLButtonElement>(`[data-start-tab="${value}"]`);
const card = (name: string) => radios('Which agent').find((r) => r.getAttribute('aria-label') === name) as HTMLButtonElement;

/** Chooses to skip permissions and confirms it. */
const skipPermissions = () => {
  click(win().querySelector('[data-start-card=skip-permissions]'));
  click([...document.querySelectorAll('[role=dialog] button')].find((b) => b.textContent === t('start-permission-skip-yes')));
};

async function open(over: Partial<Parameters<typeof StartAgent>[0]> = {}, member = false) {
  const onStart = vi.fn<OnStart>(async () => undefined);
  act(() => root.render(<MemberStartTrust.Provider value={member}><StartAgent projects={[{ node: 'n1', projectId: 'p', label: 'shop', path: '/w/shop' }]} machines={machines}
    loadKinds={async () => KINDS} inspect={async (_n, path) => ({ path, projectId: 'p', gitRoot: path, branch: 'main', portable: false })}
    onStart={onStart} onClose={() => {}} {...over} /></MemberStartTrust.Provider>));
  await flush();
  // A start for a task chooses its project's folder by itself.
  if (button('Use this folder')) click(button('Use this folder'));
  await flush();
  return onStart;
}

it('returns keyboard focus to the opener when Escape dismisses the start window', async () => {
  const opener = document.createElement('button');
  host.before(opener);
  try {
    opener.focus();
    await open({ onClose: () => root.render(null) });
    expect(win().contains(document.activeElement)).toBe(true);
    key(document.activeElement!, 'Escape');
    expect(document.querySelector('[role=dialog]')).toBeNull();
    // The dialog focus scope runs its unmount callback on the next tick.
    await act(async () => { await new Promise(resolve => setTimeout(resolve, 0)); });
    expect(document.activeElement).toBe(opener);
  } finally { opener.remove(); }
});

describe('the start window, agent cards', () => {
  it('lists the installed kinds, each a tile named by its name with Terminal or Chat, and the ones the machine cannot find in their own tab', async () => {
    await open();
    expect(radios('Which agent').map((r) => r.getAttribute('aria-label'))).toEqual(['Codex', 'Claude Code']);
    expect(tab('installed')?.textContent).toBe('Installed2');
    expect(tab('missing')?.textContent).toBe('Not installed2');
    // How it runs is the tile's description, never its name.
    const said = (r: HTMLElement) => document.getElementById(r.getAttribute('aria-describedby') ?? '')?.textContent;
    expect(said(card('Codex'))).toBe('Terminal');
    expect(said(card('Claude Code'))).toBe('Chat');
    expect(card('Codex').querySelector('.kit-avatar__icon')).not.toBeNull(); // Codex's mark
    // The first installed kind is chosen, as before.
    expect(checked('Which agent')).toBe(card('Codex'));
  });

  it('puts installed kinds from the public agent list in their own "Not tried in Agora yet" group, leaves out the ones it cannot find and never preselects one (ADR-0092)', async () => {
    const kinds: KindChoice[] = [
      { kind: 'registry-amp', name: 'Amp', installed: true, level: 3, program: 'npx' },
      ...KINDS,
      { kind: 'registry-goose', name: 'goose', installed: false, level: 3, program: 'goose' },
    ];
    await open({ loadKinds: async () => kinds });
    expect(radios('Which agent').map((r) => r.getAttribute('aria-label'))).toEqual(['Codex', 'Claude Code', 'Amp']);
    const text = group('Which agent').textContent ?? '';
    expect(text.indexOf('Claude Code')).toBeLessThan(text.indexOf('Not tried in Agora yet'));
    expect(text.indexOf('Not tried in Agora yet')).toBeLessThan(text.indexOf('Amp'));
    expect(card('Amp').textContent).toContain('Not tried yet');
    expect(checked('Which agent')?.getAttribute('aria-label')).toBe('Codex');
    // Only registry kinds: still nothing untested is chosen for the person.
    act(() => root.unmount()); root = createRoot(host);
    await open({ loadKinds: async () => [kinds[0]!] });
    expect(checked('Which agent')).toBeUndefined();
  });

  it('has no tabs when every kind is installed', async () => {
    await open({ loadKinds: async () => KINDS.filter((k) => k.installed) });
    expect(tab('installed')).toBeNull();
  });

  it('makes agent kind display names visible while retaining the raw kind id', async () => {
    await open({ loadKinds: async () => [{ kind: 'raw-kind', name: 'Grü\u3164ße\u202e', installed: true, level: 2 }] });
    const choice = radios('Which agent')[0] as HTMLButtonElement;
    expect(choice.getAttribute('aria-label')).toBe('Grü\\u{3164}ße\\u{202e}');
    expect(choice.textContent).toContain('Grü\\u{3164}ße\\u{202e}');
    expect(choice.dataset.kind).toBe('raw-kind');
    expect([...choice.textContent ?? ''].filter((c) => ['\u3164', '\u202e'].includes(c))).toEqual([]);
  });

  it('verifies visible kind names while starting the raw kind id', async () => {
    const onStart = await open({ loadKinds: async () => [{ kind: 'raw-kind', name: 'İş\u2066\u0001', installed: true, level: 2 }] });
    const choice = radios('Which agent')[0] as HTMLButtonElement;
    expect(choice.getAttribute('aria-label')).toBe('İş\\u{2066}\\u{1}');
    click(button('Start')); await flush();
    expect(onStart).toHaveBeenCalledWith('n1', expect.anything(), 'raw-kind', false, false, expect.anything(), undefined);
  });

  it('is chosen by keyboard: one tab stop, the arrows move and choose and go round, Home and End go to the ends', async () => {
    await open();
    expect(radios('Which agent').map((r) => r.tabIndex)).toEqual([0, -1]);
    key(card('Codex'), 'ArrowRight');
    expect(checked('Which agent')).toBe(card('Claude Code'));
    expect(document.activeElement).toBe(card('Claude Code'));
    key(card('Claude Code'), 'ArrowDown');
    expect(checked('Which agent')).toBe(card('Codex')); // wraps
    key(card('Codex'), 'End');
    expect(checked('Which agent')).toBe(card('Claude Code'));
    key(card('Claude Code'), 'Home');
    expect(checked('Which agent')).toBe(card('Codex'));
    expect(radios('Which agent').map((r) => r.tabIndex)).toEqual([0, -1]);
    group('Which agent').style.direction = 'rtl';
    key(card('Codex'), 'ArrowLeft'); // right to left: left is forward
    expect(checked('Which agent')).toBe(card('Claude Code'));
  });
});

describe('the start window, the plain terminal', () => {
  it('is chosen with what to start, apart from the agents, and gives the agent back', async () => {
    const onStart = await open({ loadKinds: async () => [...KINDS, { kind: 'shell', name: 'Shell', installed: true, level: 1 }] });
    expect(radios('Which agent').map((r) => r.getAttribute('aria-label'))).not.toContain('Shell');
    click(card('Claude Code'));
    const mode = (value: string) => win().querySelector<HTMLButtonElement>(`[data-start-card="${value}"]`);
    click(mode('shell'));
    expect(mode('shell')?.getAttribute('aria-checked')).toBe('true');
    expect(group('Which agent')).toBeNull();
    click(button('Start')); await flush();
    expect(onStart.mock.calls[0]?.[2]).toBe('shell');
    click(mode('new'));
    expect(checked('Which agent')).toBe(card('Claude Code'));
  });
});

describe('the start window, a long list of agents', () => {
  const many: KindChoice[] = [...KINDS, ...['Aider', 'Cursor CLI', 'goose', 'Kilo CLI'].map((name) => ({ kind: name.toLowerCase().replace(' ', '-'), name, installed: true, level: 2 }))];
  const names = () => radios('Which agent').map((r) => r.getAttribute('aria-label'));
  const field = () => win().querySelector<HTMLInputElement>('input[type=search]');
  const search = (value: string) => act(() => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(field(), value);
    field()!.dispatchEvent(new Event('input', { bubbles: true }));
  });
  it('has a search over both tabs, whose Escape leaves the window open; a short list has none', async () => {
    await open({ loadKinds: async () => many });
    search('clı');
    expect(names()).toEqual(['Cursor CLI', 'Kilo CLI']);
    expect(tab('missing')?.textContent).toBe('Not installed1');
    expect(checked('Which agent')).toBeUndefined();
    key(field()!, 'Enter');
    expect(checked('Which agent')).toBe(card('Cursor CLI'));
    search('zzz');
    expect(group('Which agent').textContent).toContain('No agent matches.');
    key(field()!, 'Escape');
    expect(win()).not.toBeNull();
    expect(names()).toHaveLength(6);
    act(() => root.unmount()); root = createRoot(host);
    await open();
    expect(field()).toBeNull();
  });
  it('keeps the pinned agents at the top, also the next time it opens, and choosing is apart from pinning', async () => {
    await open({ loadKinds: async () => many });
    const pin = (name: string) => win().querySelector<HTMLButtonElement>(`[data-pin][aria-label="Keep ${name} at the top"]`);
    click(pin('goose')); click(pin('Aider'));
    expect(names().slice(0, 3)).toEqual(['goose', 'Aider', 'Codex']);
    expect(checked('Which agent')).toBe(card('Codex'));
    expect(document.activeElement).toBe(pin('Aider'));
    act(() => root.unmount()); root = createRoot(host);
    await open({ loadKinds: async () => many });
    expect(names()[0]).toBe('goose');
    expect(pin('goose')?.getAttribute('aria-pressed')).toBe('true');
    click(pin('goose'));
    expect(names()[0]).toBe('Aider');
  });
});

describe('the start window, a kind the machine cannot find', () => {
  const why = (kind: string) => win().querySelector<HTMLDetailsElement>(`[data-missing-kind="${kind}"]`);
  it('cannot be chosen: its tab says why for each, and the chosen agent and Start stay as they were', async () => {
    const onStart = await open();
    expect(win().textContent).not.toContain('cannot find');
    click(tab('missing'));
    expect(group('Which agent')).toBeNull();
    const [gemini, old] = [...win().querySelectorAll<HTMLDetailsElement>('[data-missing-kind]')];
    expect(gemini?.open).toBe(false);
    expect(gemini?.querySelector('[data-start-missing]')?.textContent).toBe(t('start-not-installed-program', { program: 'gemini' }));
    // A kind from an older machine that does not name its program gets the general sentence.
    expect(old?.querySelector('[data-start-missing]')?.textContent).toBe(t('start-not-installed-why'));
    click(gemini?.querySelector('summary'));
    click(button('Start'));
    await flush();
    expect(onStart.mock.calls[0]?.[2]).toBe('codex');
  });

  it('makes missing program names visible, and opens on its tab when nothing is installed', async () => {
    await open({ loadKinds: async () => [{ kind: 'broken', name: 'Broken', installed: false, level: 2, program: 'ge\u202em\u3164ini' }] });
    expect(tab('missing')?.getAttribute('aria-selected')).toBe('true');
    expect(button('Start')?.disabled).toBe(true);
    const note = why('broken')?.querySelector('[data-start-missing]') as HTMLElement;
    expect(note.textContent).toContain('ge\\u{202e}m\\u{3164}ini');
    expect([...note.textContent].filter((c) => ['\u202e', '\u3164'].includes(c))).toEqual([]);
  });

  it('verifies missing program text in selection and runtime refusal paths', () => {
    const program = 'ça\u034f\ue000';
    expect(missingNote({ installed: false, program })).toEqual(['start-not-installed-program', { program: 'ça\\u{34f}\\u{e000}' }]);
    expect(refusalWords('start-program-missing', program)).toEqual(['start-not-installed-program', { program: 'ça\\u{34f}\\u{e000}' }]);
  });
});

describe('the start window, how it acts (ADR-0059, ADR-0102)', () => {
  const confirm = () => [...document.querySelectorAll<HTMLElement>('[role=dialog]')].find((d) => d.textContent?.includes(t('session-confirm-title')));
  const answer = (key: string) => click([...(confirm()?.querySelectorAll('button') ?? [])].find((b) => b.textContent === t(key)));
  const skips = () => win().querySelector<HTMLButtonElement>('[data-start-card=skip-permissions]');

  it('starts on asking; skipping permissions only opens the confirmation, every time, and is red once confirmed', async () => {
    const onStart = await open();
    const asks = () => expect(checked('Permissions')?.getAttribute('aria-label')).toBe(t('start-permission-ask'));
    asks();
    click(skips());
    // Not chosen yet: the confirmation is open, Keep asking has the focus, Start waits.
    asks();
    expect(document.activeElement?.textContent).toBe(t('session-confirm-no'));
    expect(document.activeElement?.className).toContain('kit-btn--primary');
    expect(button('Start')?.disabled).toBe(true);
    // The answer that lets it act freely is the red button.
    expect([...(confirm()?.querySelectorAll('button') ?? [])].find((b) => b.textContent === t('start-permission-skip-yes'))?.className).toContain('kit-btn--danger');
    answer('session-confirm-no');
    expect(confirm()).toBeUndefined();
    asks();
    // The arrow keys open the same confirmation; they never choose to skip on their own.
    key(radios('Permissions')[0]!, 'ArrowDown');
    expect(confirm()).toBeDefined();
    asks();
    answer('start-permission-skip-yes');
    expect(checked('Permissions')).toBe(skips());
    expect(skips()?.hasAttribute('data-risk')).toBe(true);
    expect(win().querySelector('[data-start-summary] strong')?.textContent).toContain(t('start-summary-skips'));
    // Back to asking and to skipping again: asked again.
    click(radios('Permissions')[0]);
    asks();
    click(skips());
    asks();
    answer('start-permission-skip-yes');
    click(button('Start'));
    await flush();
    expect(onStart).toHaveBeenCalledTimes(1);
    expect(onStart.mock.calls[0]![5]).toEqual({ ids: ['skip-permissions'], confirmed: ['skip-permissions'], settings: [] });
  });

  it('sends nothing that skips permissions without the confirmation, and a new kind starts over on Ask', async () => {
    const onStart = await open();
    skipPermissions();
    click(card('Claude Code'));
    click(card('Codex'));
    expect(checked('Permissions')?.getAttribute('aria-label')).toBe(t('start-permission-ask'));
    click(button('Start'));
    await flush();
    expect(onStart.mock.calls[0]![5]).toEqual({ ids: [], confirmed: [], settings: [] });
  });
});

describe('the start window, the last choice per kind per machine (ADR-0066 decision 3)', () => {
  const effort = { id: 'effort', label: 'setting-effort', values: ['low', 'high'], defaultValue: '' };
  const withEffort = (values = effort.values): KindChoice[] => [{ kind: 'codex', name: 'Codex', installed: true, level: 2, options: [skip], settings: [{ ...effort, values }] }];
  const reopen = async (kinds: KindChoice[]) => { act(() => root.unmount()); root = createRoot(host); return open({ loadKinds: async () => kinds }); };

  it('preselects the last choice for the kind on the machine, but never how it acts: that starts on Ask every time', async () => {
    const first = await open({ loadKinds: async () => withEffort() });
    expect(checked('Effort')?.textContent).toBe(t('setting-default-short'));
    click(radios('Effort').find((r) => r.textContent === 'high'));
    skipPermissions();
    click(button('Start'));
    await flush();
    expect(first.mock.calls[0]![5]).toEqual({ ids: ['skip-permissions'], confirmed: ['skip-permissions'], settings: [['effort', 'high']] });
    const again = await reopen(withEffort());
    expect(checked('Effort')?.textContent).toBe('high');
    expect(checked('Permissions')?.getAttribute('aria-label')).toBe(t('start-permission-ask'));
    click(button('Start'));
    await flush();
    expect(again.mock.calls[0]![5]).toEqual({ ids: [], confirmed: [], settings: [['effort', 'high']] });
  });

  it('ignores a remembered value the kind no longer offers', async () => {
    await open({ loadKinds: async () => withEffort() });
    click(radios('Effort').find((r) => r.textContent === 'high'));
    click(button('Start'));
    await flush();
    const later = await reopen(withEffort(['low', 'medium']));
    expect(checked('Effort')?.textContent).toBe(t('setting-default-short'));
    click(button('Start'));
    await flush();
    expect(later.mock.calls[0]![5]).toEqual({ ids: [], confirmed: [], settings: [] });
  });
});

describe('the start window, machine, preview and errors', () => {
  it('shows the machines as a segmented control with their system, named by the machine alone', async () => {
    await open();
    expect(radios('Machine').map((r) => r.textContent)).toEqual(['laptop', 'mini', 'box']);
    expect(checked('Machine')?.textContent).toBe('laptop');
    // Each has an icon (a system this build has no outline for gets the plain machine).
    for (const r of radios('Machine')) expect(r.querySelector('svg')).not.toBeNull();
    const paths = radios('Machine').map((r) => r.querySelector('path')?.getAttribute('d'));
    expect(new Set(paths).size).toBe(3);
  });

  it('previews the new agent\'s name with its avatar, by its kind, and says its colour comes when it starts', async () => {
    await open();
    const preview = () => win().querySelector('[data-start-preview]') as HTMLElement | null;
    expect(preview()?.textContent).toBe('Will appear as codex · …, with a colour picked when it starts.');
    expect(preview()?.querySelector('strong')?.textContent).toBe('codex · …');
    expect(preview()?.querySelector('.kit-avatar')).not.toBeNull();
    click(card('Claude Code'));
    expect(preview()?.querySelector('strong')?.textContent).toBe('claude · …');
    // The words follow the language (the window re-renders on the next change); the name keeps its order inside the sentence.
    setLanguage('tr');
    click(document.querySelector('[data-kind="codex"]'));
    expect(document.querySelector('[role=dialog] [data-start-preview]')?.textContent).toBe('Ajan codex · … adıyla görünecek. Rengi başlatıldığında seçilir.');
  });

  it('makes the raw kind id visible in the agent name preview', async () => {
    const raw = 'co\u3164dex\u202e';
    await open({ loadKinds: async () => [{ kind: raw, name: 'Codex', installed: true, level: 2 }] });
    const preview = win().querySelector('[data-start-preview]') as HTMLElement;
    expect(preview.querySelector('strong')?.textContent).toBe('co\\u{3164}dex\\u{202e} · …');
    expect(preview.textContent).not.toContain('\u3164');
    expect(preview.textContent).not.toContain('\u202e');
  });

  it('verifies the visible preview while starting with the raw kind id', async () => {
    const raw = 'cla\u2066ude\ue000';
    const onStart = await open({ loadKinds: async () => [{ kind: raw, name: 'Claude', installed: true, level: 3 }] });
    const preview = win().querySelector('[data-start-preview]') as HTMLElement;
    expect(preview.querySelector('strong')?.textContent).toBe('cla\\u{2066}ude\\u{e000} · …');
    click(button('Start')); await flush();
    expect(onStart).toHaveBeenCalledWith('n1', expect.anything(), raw, false, false, expect.anything(), 'chat');
  });

  it('shows the trust a machine asks for once as a step, not as an error, with its two ways (ADR-0061, t-19122)', async () => {
    await open({ onStart: async () => 'approval-not-trusted', trust: { id: 'd', key: 'k', fingerprint: '3056-9be6' }, trustedOn: () => false, askApproval: { can: () => true, ask: async () => true } });
    click(button('Start')); await flush();
    const step = win().querySelector('[data-trust-step=start]')!;
    expect(win().querySelector('.text-danger')).toBeNull();
    expect(step.querySelector('[data-trust-fingerprint]')?.textContent).toBe('3056-9be6');
    const [command, device] = [...step.querySelectorAll('[data-trust-way]')];
    // Each way has its own sentence, and what it asks for right under it.
    expect(command?.textContent).toContain('run this command'); expect(command?.textContent).toContain('agora node trust --from-hub'); expect(command?.querySelector('code')).not.toBeNull();
    expect(command?.textContent).not.toContain(t('trust-ask')); expect(device?.textContent).toContain(t('trust-ask'));
    // A start is pressed again by the person, so nothing here says that it goes on by itself.
    expect(step.textContent).toContain(t('trust-choose-again', { machine: 'laptop' }));
  });

  it('still offers the device approval ask (ADR-0061)', async () => {
    const ask = vi.fn(async () => false);
    await open({ onStart: async () => 'approval-not-trusted', trust: { id: 'd', key: 'k' }, askApproval: { can: () => true, ask } });
    click(button('Start'));
    await flush();
    const alert = win().querySelector('[role=alert]') as HTMLElement;
    expect(alert.textContent).toBe(t('trust-title', { machine: 'laptop' }));
    click(button(t('trust-ask')));
    await flush();
    expect(ask).toHaveBeenCalledTimes(1);
    const failed = [...win().querySelectorAll('[role=alert]')].find((a) => a.textContent === t('device-ask-failed'));
    expect(failed?.className).toContain('text-danger');
    expect(win().textContent).toContain('agora node trust --from-hub');
  });

  it('tells a member how to share their fingerprint when choosing a folder needs browser trust', async () => {
    const onStart = await open({
      inspect: async () => { throw new CommandError('approval.signature_invalid', {}); },
      trust: { id: 'd', key: 'k' },
    }, true);
    expect(win().querySelector('[role=alert]')?.textContent).toBe(t('trust-member-title', { machine: 'laptop' }));
    expect(win().textContent).toContain('Settings > Devices and trust'); // no fingerprint yet: where it is
    expect(win().textContent).not.toContain('agora node trust --from-hub');
    expect(onStart).not.toHaveBeenCalled();
  });
});

describe('StartAgent', () => {
  it('makes board task title and project visible', async () => {
    await open({ forTask: { projectId: 'p', project: 'Pr\u2800oject\u2066', title: 'Ta\u3164sk\u034f' } });
    const note = win().querySelector('[data-start-for-task]') as HTMLElement;
    for (const shown of ['Pr\\u{2800}oject\\u{2066}', 'Ta\\u{3164}sk\\u{34f}']) expect(note.textContent).toContain(shown);
    expect([...note.textContent].filter((c) => ['\u2800', '\u2066', '\u3164', '\u034f'].includes(c))).toEqual([]);
  });

  // Real-machine run 2026-12-03: "For the task … of proj" opened with no folder chosen.
  // Review of b003ef07b: reloading the kinds (a new `loadKinds`) dropped the folder chosen by itself and did not choose it again.
  it('for a task, chooses the project\'s folder again when reloading the kinds dropped it', async () => {
    const inspect = vi.fn(async (_n: string, path: string) => ({ path, projectId: 'p', gitRoot: path, branch: 'main', portable: false }));
    const draw = (loadKinds: (node: string) => Promise<KindChoice[]>) => act(() => root.render(<StartAgent projects={[{ node: 'n1', projectId: 'p', label: 'shop', path: '/w/shop' }]} machines={machines}
      forTask={{ projectId: 'p', project: 'shop', title: 'Fix it' }} loadKinds={loadKinds} inspect={inspect} onStart={async () => undefined} onClose={() => {}} />));
    draw(async () => KINDS);
    await flush();
    expect(inspect).toHaveBeenCalledTimes(1);
    draw(async () => KINDS); // another function: the kinds load again and the folder is dropped
    await flush();
    await flush();
    expect(inspect).toHaveBeenCalledTimes(2);
    expect(button('Use this folder')).toBeUndefined();
    expect(win().textContent).toContain('/w/shop');
  });

  it('for a task, chooses the project\'s folder by itself when the machine has exactly one', async () => {
    const inspect = vi.fn(async (_n: string, path: string) => ({ path, projectId: 'p', gitRoot: path, branch: 'main', portable: false }));
    act(() => root.render(<StartAgent projects={[{ node: 'n1', projectId: 'p', label: 'shop', path: '/w/shop' }]} machines={machines} forTask={{ projectId: 'p', project: 'shop', title: 'Fix it' }}
      loadKinds={async () => KINDS} inspect={inspect} onStart={async () => undefined} onClose={() => {}} />));
    await flush();
    expect(inspect).toHaveBeenCalledTimes(1);
    expect(inspect).toHaveBeenCalledWith('n1', '/w/shop', false);
    expect(button('Use this folder')).toBeUndefined();
    expect(win().textContent).toContain('/w/shop');
    // Changed away from, it stays the person's choice.
    click(win().querySelector('[aria-label="Change folder"]'));
    await flush();
    expect(button('Use this folder')).not.toBeUndefined();
    expect(inspect).toHaveBeenCalledTimes(1);
    // Two folders of the project on the machine: the person chooses.
    act(() => root.unmount());
    root = createRoot(host);
    inspect.mockClear();
    act(() => root.render(<StartAgent projects={[{ node: 'n1', projectId: 'p', label: 'shop', path: '/w/shop' }, { node: 'n1', projectId: 'p', label: 'shop2', path: '/w/shop2' }]} machines={machines}
      forTask={{ projectId: 'p', project: 'shop', title: 'Fix it' }} loadKinds={async () => KINDS} inspect={inspect} onStart={async () => undefined} onClose={() => {}} />));
    await flush();
    expect(inspect).not.toHaveBeenCalled();
    expect(button('Use this folder')).not.toBeUndefined();
  });

  it('verifies visible board task text in the other-project warning', async () => {
    await open({ forTask: { projectId: 'other', project: 'İş\u202e\ue000', title: '模型\u2066\u000b' } });
    expect(win().querySelector('[data-start-for-task]')?.textContent).toContain('模型\\u{2066}\\u{b}');
    const warning = win().querySelector('[role=alert]') as HTMLElement;
    expect(warning.textContent).toContain('İş\\u{202e}\\u{e000}');
    expect([...win().textContent ?? ''].filter((c) => ['\u202e', '\ue000', '\u2066', '\u000b'].includes(c))).toEqual([]);
  });

  it('makes folder-browser paths and entries visible', async () => {
    await act(async () => {
      root.render(<StartAgent projects={[]} machines={machines.slice(0, 1)} initialNode="n1" loadKinds={() => Promise.resolve([])}
        inspect={() => Promise.reject(new Error('unused'))}
        list={() => Promise.resolve({ path: '/Grü\u3164ße', parent: '/', entries: [{ name: 'ça\u2800lış', isGit: false }], truncated: false })}
        onStart={() => Promise.resolve(undefined)} onClose={() => {}} />);
    });
    const browseBtn = Array.from(document.body.querySelectorAll('button')).find((b) => b.textContent?.includes(t('start-way-browse')));
    await act(async () => { browseBtn!.click(); });
    const shown = win().textContent ?? '';
    expect([...shown].some((c) => ['\u3164', '\u2800'].includes(c))).toBe(false);
    expect(shown).toContain('/Grü\\u{3164}ße');
    expect(shown).toContain('ça\\u{2800}lış');
  });
  it('verifies folder display while navigating with the raw path', async () => {
    const list = vi.fn(async () => ({ path: '/Grü\u3164ße', parent: '/', entries: [{ name: '漢\u202e字', isGit: false }], truncated: false }));
    await act(async () => {
      root.render(<StartAgent projects={[]} machines={machines.slice(0, 1)} initialNode="n1" loadKinds={() => Promise.resolve([])} inspect={() => Promise.reject(new Error('unused'))}
        list={list} onStart={() => Promise.resolve(undefined)} onClose={() => {}} />);
    });
    const browseBtn = Array.from(document.body.querySelectorAll('button')).find((b) => b.textContent?.includes(t('start-way-browse')));
    await act(async () => { browseBtn!.click(); });
    expect(win().textContent).toContain('Grü\\u{3164}ße');
    const folder = Array.from(win().querySelectorAll('button')).find((b) => b.textContent?.includes('漢\\u{202e}字'));
    await act(async () => { folder!.click(); });
    expect(list).toHaveBeenLastCalledWith('n1', '/Grü\u3164ße/漢\u202e字');
  });

  it('ignores stale directory listings from a previous machine after switching', async () => {
    const machines: MachineModel[] = [
      { id: 'n1', name: 'Node 1', online: true, os: 'linux', binary: '', agentsRunning: 0, terminalsOpen: 0, memoryBytes: 0, lastSeenMs: 0 },
      { id: 'n2', name: 'Node 2', online: true, os: 'linux', binary: '', agentsRunning: 0, terminalsOpen: 0, memoryBytes: 0, lastSeenMs: 0 },
    ];
    let resolveN1!: (v: DirectoryListing) => void;
    const list = (node: string) =>
      node === 'n1'
        ? new Promise<DirectoryListing>((r) => { resolveN1 = r; })
        : Promise.resolve({ path: '/n2-home', parent: '/', entries: [{ name: 'n2-folder', isGit: false }], truncated: false });

    await act(async () => {
      root.render(
        <StartAgent
          projects={[]}
          machines={machines}
          initialNode="n1"
          loadKinds={() => Promise.resolve([])}
          inspect={() => Promise.reject(new Error('unused'))}
          list={list}
          onStart={() => Promise.resolve(undefined)}
          onClose={() => {}}
        />,
      );
    });

    const browseBtn = Array.from(document.body.querySelectorAll('button')).find((b) => b.textContent?.includes(t('start-way-browse')));
    await act(async () => { browseBtn!.click(); });

    // The machine is a segment of the Machine control, named by the machine alone.
    const n2Btn = radios('Machine').find((b) => b.textContent === 'Node 2');
    await act(async () => { n2Btn!.click(); });

    await act(async () => {
      resolveN1({ path: '/n1-stale-home', parent: '/', entries: [{ name: 'n1-stale-folder', isGit: false }], truncated: false });
    });

    expect(document.body.textContent ?? '').not.toContain('n1-stale-folder');
  });

  it('says the person\'s role when the hub refused the folder picker for it, and the device sentence only for a device (#1044)', async () => {
    const machines: MachineModel[] = [{ id: 'n1', name: 'Node 1', online: true, os: 'linux', binary: '', agentsRunning: 0, terminalsOpen: 0, memoryBytes: 0, lastSeenMs: 0 }];
    const shown = async (refusal: Error) => {
      await act(async () => {
        root.render(
          <StartAgent key={refusal.message + JSON.stringify((refusal as CommandError).params ?? {})} projects={[]} machines={machines} initialNode="n1" loadKinds={() => Promise.resolve([])}
            inspect={() => Promise.reject(new Error('unused'))} list={() => Promise.reject(refusal)} onStart={() => Promise.resolve(undefined)} onClose={() => {}} />,
        );
      });
      const browseBtn = Array.from(document.body.querySelectorAll('button')).find((b) => b.textContent?.includes(t('start-way-browse')));
      await act(async () => { browseBtn!.click(); });
      return document.body.querySelector('[role="alert"]')?.textContent ?? '';
    };
    // The hub: this person's role may not look into folders (ADR-0049), named by the refused command.
    expect(await shown(new CommandError('auth.forbidden', { action: 'DirectoryList' }))).toBe(t('start-directory-role'));
    // The machine: this device is limited to other projects.
    expect(await shown(new CommandError('auth.forbidden', { action: 'directory' }))).toBe(t('start-directory-forbidden'));
    expect(await shown(new CommandError('node.offline', { node_id: 'n1' }))).toBe(t('start-browse-failed'));
    // t-2937: a trusted browser whose clock is far off is told about the clocks, not that the folder could not be listed.
    expect(await shown(new CommandError('approval.expired', { approval_id: 'directory' }))).toBe(t('approval-clock-off'));
  });

  it('gives Browse the machine-trust notice a choice gives, when the machine does not trust this browser yet (RM-26)', async () => {
    const machines: MachineModel[] = [{ id: 'n1', name: 'Node 1', online: true, os: 'linux', binary: '', agentsRunning: 0, terminalsOpen: 0, memoryBytes: 0, lastSeenMs: 0 }];
    const ask = vi.fn(async () => false);
    let trusted = false;
    await act(async () => {
      root.render(
        <StartAgent projects={[]} machines={machines} initialNode="n1" loadKinds={() => Promise.resolve([])} trust={{ id: 'd', key: 'k' }}
          askApproval={{ can: () => true, ask }} inspect={() => Promise.reject(new Error('unused'))}
          list={() => trusted ? Promise.resolve({ path: '/trusted-now', parent: '/', entries: [], truncated: false }) : Promise.reject(new CommandError('approval.signature_invalid', {}))} onStart={() => Promise.resolve(undefined)} onClose={() => {}} />,
      );
    });
    const browseBtn = Array.from(document.body.querySelectorAll('button')).find((b) => b.textContent?.includes(t('start-way-browse')));
    await act(async () => { browseBtn!.click(); });
    const alerts = [...document.body.querySelectorAll('[role="alert"]')].map((a) => a.textContent);
    expect(alerts).toContain(t('trust-title', { machine: 'Node 1' }));
    expect(alerts).not.toContain(t('start-browse-failed'));
    // The browse panel is closed, and the command that fixes it is shown as for a choice.
    expect(document.body.querySelector(`[aria-label="${t('start-browse-close')}"]`)).toBeNull();
    expect(document.body.textContent).toContain('agora node trust --from-hub');
    // Nothing is asked by itself: the person still clicks to ask for an approval.
    expect(ask).not.toHaveBeenCalled();
    // Once the machine trusts the browser, Browse lists and the notice is gone.
    trusted = true;
    const again = Array.from(document.body.querySelectorAll('button')).find((b) => b.textContent?.includes(t('start-way-browse')));
    await act(async () => { again!.click(); });
    expect([...document.body.querySelectorAll('[role="alert"]')].map((a) => a.textContent)).not.toContain(t('trust-title', { machine: 'Node 1' }));
    expect(document.body.textContent).toContain('trusted-now');
  });
});

describe('once the machine trusts this browser (t-19122)', () => {
  const machines: MachineModel[] = [{ id: 'n1', name: 'Node 1', online: true, os: 'linux', binary: '', agentsRunning: 0, terminalsOpen: 0, memoryBytes: 0, lastSeenMs: 0 }];
  // One function for every drawing, as in the app: a new one reads the agents again and drops the choice.
  const kinds = async (): Promise<KindChoice[]> => [{ kind: 'codex', name: 'Codex', installed: true, level: 1 }];
  const refuse = (..._asked: unknown[]): Promise<never> => Promise.reject(new CommandError('approval.signature_invalid', {}));
  const info = { path: '/work/shop', projectId: 'p', gitRoot: '', branch: '', portable: false };
  const draw = async (said: boolean | undefined, over: Partial<Parameters<typeof StartAgent>[0]>) => { await act(async () => {
    root.render(<StartAgent projects={[{ node: 'n1', path: '/work/shop', label: 'shop', projectId: 'p' }]} machines={machines} initialNode="n1" loadKinds={kinds}
      trust={{ id: 'd', key: 'k' }} trustedOn={() => said} inspect={refuse} onStart={() => Promise.resolve(undefined)} onClose={() => {}} {...over} />);
  }); };
  const step = () => document.querySelector('[data-trust-step]');
  const use = async () => { const b = document.querySelector<HTMLElement>('[data-start-use-folder]')!; await act(async () => { b.click(); }); };

  it('the refused folder is asked for again by itself, once', async () => {
    const inspect = vi.fn(refuse);
    await draw(false, { inspect }); await use();
    expect(step()?.textContent).toContain(t('trust-goes-on', { machine: 'Node 1' }));
    expect(inspect).toHaveBeenCalledTimes(1);
    await draw(false, { inspect }); expect(inspect).toHaveBeenCalledTimes(1); // another change of the view
    inspect.mockImplementation(async () => info as never);
    await draw(true, { inspect });
    expect(inspect).toHaveBeenCalledTimes(2); expect(inspect.mock.calls[1]).toEqual(inspect.mock.calls[0]); expect(step()).toBeNull();
  });
  it('a machine that says yes and still refuses is not asked in a circle', async () => {
    const inspect = vi.fn(refuse);
    await draw(false, { inspect }); await use(); await draw(true, { inspect });
    expect(inspect).toHaveBeenCalledTimes(2); expect(step()).not.toBeNull();
    await draw(true, { inspect }); expect(inspect).toHaveBeenCalledTimes(2);
    expect(step()?.textContent).toContain(t('trust-choose-again', { machine: 'Node 1' }));
  });
  it('a machine that has not said whom it trusts promises nothing, and its first yes still goes on', async () => {
    const inspect = vi.fn(refuse);
    await draw(undefined, { inspect }); await use();
    expect(step()?.textContent).toContain(t('trust-choose-again', { machine: 'Node 1' }));
    inspect.mockImplementation(async () => info as never);
    await draw(true, { inspect });
    expect(inspect).toHaveBeenCalledTimes(2); expect(step()).toBeNull();
  });
  it('a refused start is never pressed by itself: the window says that it can be pressed now', async () => {
    const onStart = vi.fn(async () => 'approval-not-trusted');
    const over = { inspect: async () => info, loadKinds: kinds, onStart };
    await draw(false, over); await use();
    const start = [...document.querySelectorAll('button')].find((b) => b.textContent === 'Start')!;
    await act(async () => { start.click(); });
    expect(step()).not.toBeNull();
    await draw(true, over);
    expect(onStart).toHaveBeenCalledTimes(1); expect(step()).toBeNull();
    expect(document.querySelector('[data-start-now-trusted]')?.textContent).toBe(t('trust-now', { machine: 'Node 1' }));
  });
});

describe('the start window, the account (ADR-0134 decision 4, M3.10)', () => {
  const WORK = 'acct-0123456789abcdef', HOME = 'acct-fedcba9876543210';
  const withAccounts: KindChoice[] = [{ kind: 'codex', name: 'Codex', installed: true, level: 2, accounts: true }, { kind: 'claude', name: 'Claude Code', installed: true, level: 3 }];
  const rows = [
    { id: WORK, label: 'Work', status: 'ready' as const, chosen: true },
    { id: HOME, label: 'Home', status: 'needs-login' as const, chosen: false },
  ];
  const field = () => win().querySelector<HTMLButtonElement>('[role=combobox][aria-label="Account"]');
  const options = () => { if (field()?.getAttribute('aria-expanded') !== 'true') click(field()); return [...win().querySelectorAll<HTMLElement>('[role=option]')]; };
  const pick = (value: string) => click(options().find((o) => o.dataset.value === value));

  it('lists the machine\'s accounts for a kind that takes them, starts with the machine\'s choice by default and sends nothing for it', async () => {
    const loadAccounts = vi.fn(async () => rows);
    const onStart = await open({ loadKinds: async () => withAccounts, loadAccounts });
    expect(loadAccounts).toHaveBeenCalledWith('n1', 'codex');
    expect(options().map((o) => [o.dataset.value, ...[...o.querySelectorAll('span')].map((x) => x.textContent)])).toEqual([
      ['', "This machine's choice (Work)"], [WORK, 'Work', 'signed in'], [HOME, 'Home', 'needs sign-in'], ['none', "The tool's own sign-in"],
    ]);
    click(button('Start'));
    await flush();
    expect(onStart.mock.calls[0]![5]).not.toHaveProperty('account');
  });

  it('sends the account chosen, or none, and says when it may need a sign-in', async () => {
    const onStart = await open({ loadKinds: async () => withAccounts, loadAccounts: async () => rows });
    pick(HOME);
    expect(win().querySelector('[data-start-account-login]')?.textContent).toContain(`agora node account login ${HOME}`);
    click(button('Start'));
    await flush();
    expect(onStart.mock.calls[0]![5].account).toBe(HOME);
    pick('none');
    expect(win().querySelector('[data-start-account-login]')).toBeNull();
    click(button('Start'));
    await flush();
    expect(onStart.mock.calls[1]![5].account).toBe('none');
  });

  it('offers "the tool\'s own sign-in" once when the machine chose no account, as its default', async () => {
    await open({ loadKinds: async () => withAccounts, loadAccounts: async () => rows.map((r) => ({ ...r, chosen: false })) });
    expect(options().map((o) => o.dataset.value)).toEqual(['', WORK, HOME]);
    expect(options()[0]!.textContent).toBe("The tool's own sign-in");
  });

  it('has no account row for a kind that cannot take one, for a window that may not list them, or when the machine has none', async () => {
    const loadAccounts = vi.fn(async () => rows);
    await open({ loadKinds: async () => withAccounts, loadAccounts });
    click(card('Claude Code'));
    await flush();
    expect(win().querySelector('[data-start-account]')).toBeNull();
    act(() => root.unmount()); root = createRoot(host);
    await open({ loadKinds: async () => withAccounts });
    expect(win().querySelector('[data-start-account]')).toBeNull();
    act(() => root.unmount()); root = createRoot(host);
    await open({ loadKinds: async () => withAccounts, loadAccounts: async () => [] });
    expect(win().querySelector('[data-start-account]')).toBeNull();
  });

  it('says when the accounts could not be listed, starts with the machine\'s choice, and looks again on request', async () => {
    let fail = true;
    const loadAccounts = vi.fn(async () => { if (fail) throw new Error('refused'); return rows; });
    const onStart = await open({ loadKinds: async () => withAccounts, loadAccounts });
    expect(win().querySelector('[data-start-account="failed"]')?.textContent).toContain('could not be listed');
    fail = false;
    click(win().querySelector(`button[aria-label="${t('start-account-refresh')}"]`));
    await flush();
    expect(field()).not.toBeNull();
    click(button('Start'));
    await flush();
    expect(onStart.mock.calls[0]![5]).not.toHaveProperty('account');
  });
});

// t-979 F1 (gmktec's Linux checklist): the folder line says where the agent works, which "Create an isolated working copy" changes.
describe('the start window, the folder line', () => {
  it('says the agent works in the folder, or in an isolated copy of it once the box is checked', async () => {
    await open();
    const box = [...win().querySelectorAll('label')].find((l) => l.textContent?.includes(t('start-separate-worktree')))?.querySelector('input');
    expect(win().textContent).toContain(t('start-in-directory'));
    expect(win().textContent).not.toContain(t('start-in-worktree'));
    click(box);
    expect(box?.checked).toBe(true);
    expect(win().textContent).toContain(t('start-in-worktree'));
    expect(win().textContent).not.toContain(t('start-in-directory'));
    click(box);
    expect(win().textContent).toContain(t('start-in-directory'));
  });
});
