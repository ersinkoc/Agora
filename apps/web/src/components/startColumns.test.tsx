// @vitest-environment jsdom
// t-4533 (the maintainer, 2026-12-08): the start window scrolled so far that the options and "How it acts" fell out of view. On a wide
// window it is three columns side by side, each with its own part: where (machine, folder, its options), which agent (kinds, account,
// conversation) and how it acts (settings, the permission choice with its confirmation). Start stays in the footer under all three.
// Only the layout changes: the guards and what is sent are the start window's own tests (startAgent.test.tsx).
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { MachineModel } from '../net/view';
import { StartAgent, type KindChoice } from './StartAgent';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); localStorage.clear(); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const machines: MachineModel[] = [{ id: 'n1', name: 'laptop', os: 'linux', online: true, agentsRunning: 0, lastSeenMs: 0 }];
const KINDS: KindChoice[] = [
  { kind: 'codex', name: 'Codex', installed: true, level: 2, options: [{ id: 'skip-permissions', label: 'option-skip-permissions', skipsPermissions: true }],
    settings: [{ id: 'effort', label: 'setting-effort', values: ['low', 'medium', 'high'], defaultValue: 'medium' }] },
  { kind: 'claude', name: 'Claude Code', installed: true, level: 3 },
];

const flush = () => act(async () => { await Promise.resolve(); await Promise.resolve(); });
const win = () => document.querySelector('[role=dialog][aria-label="Start an agent"]') as HTMLElement;
const column = (name: string) => win().querySelector(`[data-start-column="${name}"]`) as HTMLElement | null;
const button = (text: string) => [...win().querySelectorAll('button')].find((b) => b.textContent?.trim() === text) as HTMLButtonElement | undefined;
const click = (el: Element | null | undefined) => { if (!el) throw new Error('missing element'); act(() => { (el as HTMLElement).click(); }); };

async function open(choose: boolean) {
  act(() => root.render(<StartAgent projects={[{ node: 'n1', projectId: 'p', label: 'shop', path: '/w/shop' }]} machines={machines}
    loadKinds={async () => KINDS} inspect={async (_n, path) => ({ path, projectId: 'p', gitRoot: path, branch: 'main', portable: false })}
    onStart={vi.fn(async () => undefined)} onClose={() => {}} />));
  await flush();
  if (choose) { click([...win().querySelectorAll('button')].find((b) => b.textContent?.includes('/w/shop'))); await flush(); }
}

describe('the start window in three columns', () => {
  it('puts where, which agent and how it acts side by side, with Start under them', async () => {
    await open(true);
    const where = column('where'), agent = column('agent'), how = column('how');
    expect(where && agent && how).toBeTruthy();
    expect(win().querySelector('[data-start-columns]')?.children.length).toBe(3);
    // Where: the machine and the chosen folder with its options.
    expect(where?.querySelector('[role=radiogroup][aria-label="Machine"]')).not.toBeNull();
    expect(where?.textContent).toContain('/w/shop');
    expect(where?.textContent).toContain('Create an isolated working copy');
    // Which agent: the kind cards.
    expect(agent?.querySelector('[role=radiogroup][aria-label="Which agent"]')).not.toBeNull();
    // How it acts: the kind's settings and the permission choice, and its confirmation opens there.
    expect(how?.querySelector('[data-setting="effort"]')).not.toBeNull();
    const acts = how?.querySelector('[role=radiogroup][aria-label="How it acts"]');
    expect(acts).not.toBeNull();
    click([...(acts?.querySelectorAll('[role=radio]') ?? [])].find((r) => r.textContent?.includes("Don't ask")));
    expect(how?.querySelector('[role=alertdialog]')).not.toBeNull();
    // Start is outside the columns, and still waits for the confirmation.
    const start = button('Start');
    expect(start && !win().querySelector('[data-start-columns]')?.contains(start)).toBe(true);
    expect(start?.disabled).toBe(true);
  });

  it('before a folder is chosen, the agent and how-it-acts columns say to choose one first', async () => {
    await open(false);
    expect(column('agent')?.querySelector('[data-start-wait]')?.textContent).toBe('Choose a folder first.');
    expect(column('how')?.querySelector('[data-start-wait]')?.textContent).toBe('Choose a folder first.');
    expect(win().querySelector('[role=radiogroup][aria-label="Which agent"]')).toBeNull();
  });

  it('says so in how it acts when the agent has nothing to choose there', async () => {
    await open(true);
    click(win().querySelector('[role=radio][aria-label="Claude Code"]'));
    expect(column('how')?.querySelector('[data-start-nothing]')?.textContent).toBe('Claude Code has nothing to set here.');
  });
});
