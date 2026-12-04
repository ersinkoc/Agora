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
  const row = (title: string) => radios('Conversation').find((r) => r.textContent?.includes(title));

  it('lists the folder\'s conversations for a kind that keeps them, starts a new one by default and sends nothing for it', async () => {
    const loadSessions = vi.fn(async () => rows);
    const onStart = await open({ loadKinds: async () => withSessions, loadSessions });
    expect(loadSessions).toHaveBeenCalledWith('n1', '/w/shop', 'codex', '');
    expect(radios('Conversation').map((r) => r.textContent?.split(/\d/)[0]?.trim())).toEqual([NEW, 'Fix the login redirect', 'Conversation without a title', 'Add tests']);
    expect(radios('Conversation')[0]!.getAttribute('aria-checked')).toBe('true');
    click(button('Start'));
    await flush();
    expect(onStart.mock.calls[0]![5]).not.toHaveProperty('session');
  });

  it('sends the conversation picked, warns about one written to a moment ago, and never offers one an agent holds', async () => {
    const onOpenAgent = vi.fn();
    const onStart = await open({ loadKinds: async () => withSessions, loadSessions: async () => rows, onOpenAgent });
    expect(row('Fix the login redirect')!.disabled).toBe(true);
    expect(row('Fix the login redirect')!.textContent).toContain('Open in Agora');
    click(button('Go to it'));
    expect(onOpenAgent).toHaveBeenCalledWith('n1', 'agent-7');
    click(row('Add tests'));
    expect(win().querySelector('[data-start-session-recent]')?.textContent).toContain('another terminal');
    click(button('Start'));
    await flush();
    expect(onStart.mock.calls[0]![5].session).toBe('s-hot');
    click(row('Conversation without a title'));
    expect(win().querySelector('[data-start-session-recent]')).toBeNull();
    click(button('Start'));
    await flush();
    expect(onStart.mock.calls[1]![5].session).toBe('s-old');
  });

  it('starts a picked conversation in its own folder, never in a separate worktree', async () => {
    const onStart = await open({ loadKinds: async () => withSessions, loadSessions: async () => rows });
    const box = () => [...win().querySelectorAll<HTMLInputElement>('input[type=checkbox]')].find((b) => b.parentElement?.textContent?.includes(t('start-separate-worktree')))!;
    click(box());
    expect(box().checked).toBe(true);
    click(row('Add tests'));
    expect(box().checked).toBe(false);
    expect(box().disabled).toBe(true);
    expect(win().querySelector('[data-start-session-folder]')?.textContent).toBe(t('start-session-own-folder'));
    click(button('Start'));
    await flush();
    expect(onStart.mock.calls[0]![3]).toBe(false);
    expect(onStart.mock.calls[0]![5].session).toBe('s-hot');
    click(radios('Conversation')[0]);
    expect(box().checked).toBe(true);
    expect(win().querySelector('[data-start-session-folder]')).toBeNull();
    click(button('Start'));
    await flush();
    expect(onStart.mock.calls[1]![3]).toBe(true);
  });

  it('has no list for a kind that keeps none, for a window that may not list them, or when the folder has none', async () => {
    const loadSessions = vi.fn(async () => rows);
    await open({ loadKinds: async () => withSessions, loadSessions });
    click(card('Claude Code'));
    await flush();
    expect(win().querySelector('[data-start-session]')).toBeNull();
    act(() => root.unmount()); root = createRoot(host);
    await open({ loadKinds: async () => withSessions });
    expect(win().querySelector('[data-start-session]')).toBeNull();
    act(() => root.unmount()); root = createRoot(host);
    await open({ loadKinds: async () => withSessions, loadSessions: async () => [] });
    expect(win().querySelector('[data-start-session]')).toBeNull();
  });

  it('says when the list failed, still starts a new conversation, and looks again on request', async () => {
    let fail = true;
    const loadSessions = vi.fn(async () => { if (fail) throw new Error('refused'); return rows; });
    const onStart = await open({ loadKinds: async () => withSessions, loadSessions });
    expect(win().querySelector('[data-start-session="failed"]')?.textContent).toContain('could not be listed');
    click(button('Start'));
    await flush();
    expect(onStart.mock.calls[0]![5]).not.toHaveProperty('session');
    fail = false;
    click(button('Look again'));
    await flush();
    expect(radios('Conversation')).toHaveLength(4);
  });

  it('forgets the picked conversation when the folder changes', async () => {
    const onStart = await open({ loadKinds: async () => withSessions, loadSessions: async () => rows });
    click(row('Add tests'));
    click(button('Change folder'));
    click(button('Use this folder'));
    await flush();
    click(button('Start'));
    await flush();
    expect(onStart.mock.calls[0]![5]).not.toHaveProperty('session');
  });
});
