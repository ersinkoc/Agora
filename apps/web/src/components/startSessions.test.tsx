// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { MachineModel } from '../net/view';
import { StartAgent, type KindChoice } from './StartAgent';
import type { SessionRow } from '../net/sessions';

// ADR-0154: the start window's earlier conversations of a kind in the chosen folder.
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
const group = (name: string) => win().querySelector(`[role=radiogroup][aria-label="${name}"]`) as HTMLElement;
const radios = (name: string) => [...group(name).querySelectorAll<HTMLButtonElement>('[role=radio]')];
const card = (name: string) => radios('Which agent').find((r) => r.getAttribute('aria-label') === name) as HTMLButtonElement;

async function open(over: Partial<Parameters<typeof StartAgent>[0]> = {}) {
  const onStart = vi.fn<OnStart>(async () => undefined);
  act(() => root.render(<StartAgent projects={[{ node: 'n1', projectId: 'p', label: 'shop', path: '/w/shop' }]} machines={machines}
    loadKinds={async () => KINDS} inspect={async (_n, path) => ({ path, projectId: 'p', gitRoot: path, branch: 'main', portable: false })}
    onStart={onStart} onClose={() => {}} {...over} />));
  await flush();
  // A start for a task chooses its project's folder by itself.
  if (button('Use this folder')) click(button('Use this folder'));
  await flush();
  return onStart;
}

describe('the start window, earlier conversations (ADR-0154)', () => {
  const NEW = 'New conversation';
  const withSessions: KindChoice[] = [{ kind: 'codex', name: 'Codex', installed: true, level: 2, sessions: true }, { kind: 'claude', name: 'Claude Code', installed: true, level: 3 }];
  const now = Date.now();
  const rows: SessionRow[] = [
    { id: 's-run', title: 'Fix the login redirect', startedAtMs: now - 7_200_000, updatedAtMs: now - 60_000, state: 'running', agentId: 'agent-7' },
    { id: 's-old', title: '', startedAtMs: now - 86_400_000, updatedAtMs: now - 3_600_000, state: 'none', agentId: '' },
    { id: 's-hot', title: 'Add tests', startedAtMs: now - 600_000, updatedAtMs: now - 30_000, state: 'recent', agentId: '' },
  ];
  const row = (title: string) => radios('Earlier conversations').find((r) => r.textContent?.includes(title));
  const choice = () => win().querySelector('[data-start-session-choice]') as HTMLElement | null;
  const continueTab = () => choice()?.querySelector<HTMLButtonElement>('[data-start-card=continue]');
  const newTab = () => [...(choice()?.querySelectorAll<HTMLButtonElement>('[role=radio]') ?? [])].find((b) => b.getAttribute('aria-label') === NEW);
  const said = () => document.getElementById(continueTab()?.getAttribute('aria-describedby') ?? '')?.textContent;

  it('shows New conversation / Continue one (N) at the top of the agent column, defaults to New, and reveals the list on Continue one', async () => {
    const loadSessions = vi.fn(async () => rows);
    const onStart = await open({ loadKinds: async () => withSessions, loadSessions });
    expect(loadSessions).toHaveBeenCalledWith('n1', '/w/shop', 'codex', '');
    expect(choice()).not.toBeNull();
    expect(newTab()?.getAttribute('aria-checked')).toBe('true');
    expect(said()).toBe('3 in this folder');
    expect(win().querySelector('[data-start-session]')).toBeNull();
    expect(button('Start')).toBeDefined();
    click(button('Start'));
    await flush();
    expect(onStart.mock.calls[0]![5]).not.toHaveProperty('session');

    click(continueTab());
    expect(continueTab()?.getAttribute('aria-checked')).toBe('true');
    expect(radios('Earlier conversations').map((r) => r.querySelector('.start-session__title')?.textContent)).toEqual(['Fix the login redirect', 'Conversation without a title', 'Add tests']);
    expect(button('Continue')).toBeDefined();
    // Auto-selects the first startable row (s-old) when switching to Continue one.
    expect(row('Conversation without a title')!.getAttribute('aria-checked')).toBe('true');
  });

  it('sends the conversation picked, warns about one written to a moment ago, and never offers one an agent holds', async () => {
    const onOpenAgent = vi.fn();
    const onStart = await open({ loadKinds: async () => withSessions, loadSessions: async () => rows, onOpenAgent });
    click(continueTab());
    expect(row('Fix the login redirect')!.disabled).toBe(true);
    expect(row('Fix the login redirect')!.textContent).toContain('Open in Agora');
    click(button('Go to its agent'));
    expect(onOpenAgent).toHaveBeenCalledWith('n1', 'agent-7');
    click(row('Add tests'));
    expect(win().querySelector('[data-start-session-recent] [role=alert]')?.textContent).toBe(t('start-session-recent-title'));
    expect(win().querySelector('[data-start-session-recent]')?.textContent).toContain(t('start-session-recent'));
    click(button('Continue'));
    await flush();
    expect(onStart.mock.calls[0]![5].session).toBe('s-hot');
    click(row('Conversation without a title'));
    expect(win().querySelector('[data-start-session-recent]')).toBeNull();
    click(button('Continue'));
    await flush();
    expect(onStart.mock.calls[1]![5].session).toBe('s-old');
  });

  it('starts a picked conversation in its own folder, never in a separate worktree', async () => {
    const onStart = await open({ loadKinds: async () => withSessions, loadSessions: async () => rows });
    const box = () => [...win().querySelectorAll<HTMLInputElement>('input[type=checkbox]')].find((b) => b.parentElement?.textContent?.includes(t('start-separate-worktree')))!;
    click(box());
    expect(box().checked).toBe(true);
    click(continueTab());
    click(row('Add tests'));
    expect(box().checked).toBe(false);
    expect(box().disabled).toBe(true);
    expect(win().textContent).toContain(t('start-session-own-folder'));
    click(button('Continue'));
    await flush();
    expect(onStart.mock.calls[0]![3]).toBe(false);
    expect(onStart.mock.calls[0]![5].session).toBe('s-hot');
    click(newTab());
    expect(box().checked).toBe(true);
    expect(win().textContent).not.toContain(t('start-session-own-folder'));
    click(button('Start'));
    await flush();
    expect(onStart.mock.calls[1]![3]).toBe(true);
  });

  it('keeps New when the next agent’s earlier conversations arrive late', async () => {
    let finish!: (rows: SessionRow[]) => void;
    const onStart = await open({
      loadKinds: async () => withSessions.map((k) => ({ ...k, sessions: true })),
      loadSessions: async (_node, _path, kind) => kind === 'codex' ? rows : new Promise<SessionRow[]>((resolve) => { finish = resolve; }),
    });
    click(continueTab());
    click(card('Claude Code'));
    await flush();
    click(newTab());
    await act(async () => { finish(rows); });
    expect(newTab()?.getAttribute('aria-checked')).toBe('true');
    click(button('Start'));
    await flush();
    expect(onStart.mock.calls[0]![5]).not.toHaveProperty('session');
  });

  it('shows unknown count while loading, says when the folder has none, and turns the card off when the kind keeps none', async () => {
    let resolveRows!: (rows: SessionRow[]) => void;
    const loadSessions = vi.fn(() => new Promise<SessionRow[]>((r) => { resolveRows = r; }));
    await open({ loadKinds: async () => withSessions, loadSessions });
    expect(said()).toBe('Looking in this folder…');
    await act(async () => { resolveRows([]); await Promise.resolve(); });
    expect(said()).toBe('None in this folder');
    click(continueTab());
    expect(win().querySelector('[data-start-session="empty"]')?.textContent).toContain('No earlier conversations in this folder');
    expect(win().querySelector('[data-start-session="empty"]')?.textContent).toContain('Conversations kept in another storage folder are not listed.');
    expect(button('Continue')?.disabled).toBe(true);

    click(card('Claude Code'));
    await flush();
    expect(continueTab()?.disabled).toBe(true);
    expect(newTab()?.getAttribute('aria-checked')).toBe('true');
    expect(win().querySelector('[data-start-session]')).toBeNull();
    act(() => root.unmount()); root = createRoot(host);
    await open({ loadKinds: async () => withSessions });
    expect(choice()).toBeNull();
    expect(win().querySelector('[data-start-session]')).toBeNull();
  });

  it('says when the list failed, still starts a new conversation, and looks again on request', async () => {
    let fail = true;
    const loadSessions = vi.fn(async () => { if (fail) throw new Error('refused'); return rows; });
    const onStart = await open({ loadKinds: async () => withSessions, loadSessions });
    expect(said()).toBe('Looking in this folder…');
    click(button('Start'));
    await flush();
    expect(onStart.mock.calls[0]![5]).not.toHaveProperty('session');
    click(continueTab());
    expect(win().querySelector('[data-start-session="failed"]')?.textContent).toContain('could not be listed');
    fail = false;
    click(win().querySelector(`button[aria-label="${t('start-session-refresh')}"]`));
    await flush();
    expect(said()).toBe('3 in this folder');
    expect(radios('Earlier conversations')).toHaveLength(3);
  });

  it('forgets the picked conversation when the folder changes', async () => {
    const onStart = await open({ loadKinds: async () => withSessions, loadSessions: async () => rows });
    click(continueTab());
    click(row('Add tests'));
    click(win().querySelector('[aria-label="Change folder"]'));
    click(button('Use this folder'));
    await flush();
    expect(newTab()?.getAttribute('aria-checked')).toBe('true');
    click(button('Start'));
    await flush();
    expect(onStart.mock.calls[0]![5]).not.toHaveProperty('session');
  });
});
