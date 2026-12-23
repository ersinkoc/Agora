// @vitest-environment jsdom
// The start window on a phone: one step open at a time, each closed one saying what is chosen there, the folder's button in the footer, and
// the window above the touch keyboard. What is shown at which width is app.css; here is what the steps say and which one is open.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { MachineModel } from '../net/view';
import { StartAgent, type KindChoice } from './StartAgent';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); localStorage.clear(); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); vi.unstubAllGlobals(); });

const machine = (id: string, name: string, os = 'linux'): MachineModel => ({ id, name, os, online: true, agentsRunning: id === 'n2' ? 2 : 0, lastSeenMs: 0 });
const KINDS: KindChoice[] = [
  { kind: 'codex', name: 'Codex', installed: true, level: 2, options: [{ id: 'skip-permissions', label: 'option-skip-permissions', skipsPermissions: true }],
    settings: [{ id: 'effort', label: 'setting-effort', values: ['low', 'high'], defaultValue: '' }] },
  { kind: 'claude', name: 'Claude Code', installed: true, level: 3 },
];
const flush = () => act(async () => { await Promise.resolve(); await Promise.resolve(); });
const win = () => document.querySelector('[role=dialog][aria-label="Start an agent"]') as HTMLElement;
const column = (name: string) => win().querySelector(`[data-start-column="${name}"]`) as HTMLElement;
const open = () => win().querySelector('[data-start-column][data-open]')?.getAttribute('data-start-column');
const head = (name: string) => column(name).querySelector('[data-start-open]') as HTMLButtonElement;
const chosen = (name: string) => column(name).querySelector('[data-start-chosen]')?.textContent;
const useFolder = () => win().querySelector('[data-start-use-folder]') as HTMLButtonElement | null;
const click = (el: Element | null | undefined) => { if (!el) throw new Error('missing element'); act(() => { (el as HTMLElement).click(); }); };
/** A tap or a mouse click, which unlike the keyboard's has a count. */
const tap = (el: Element | null | undefined) => { if (!el) throw new Error('missing element'); act(() => { el.dispatchEvent(new MouseEvent('click', { bubbles: true, detail: 1 })); }); };

async function render(over: Partial<Parameters<typeof StartAgent>[0]> = {}) {
  act(() => root.render(<StartAgent projects={[{ node: 'n1', projectId: 'p', label: 'shop', path: '/w/shop' }]} machines={[machine('n1', 'laptop')]}
    loadKinds={async () => KINDS} inspect={async (_n, path) => ({ path, projectId: 'p', gitRoot: path, branch: 'main', portable: false })}
    onStart={async () => undefined} onClose={() => {}} {...over} />));
  await flush();
}

describe('the start window, one step at a time', () => {
  it('goes from the folder to the agent to the settings, and each closed step says what is chosen there', async () => {
    await render();
    expect(open()).toBe('where');
    expect(head('agent').disabled).toBe(true);
    expect(useFolder()?.textContent).toBe('Use shop');
    click(useFolder()); await flush();
    expect(open()).toBe('agent');
    expect(useFolder()).toBeNull();
    expect(chosen('where')).toBe('laptop · shop');
    expect(head('where').getAttribute('aria-label')).toBe('Where, laptop · shop');
    expect(chosen('how')).toBe('Default');
    // The keyboard only moves through the agents; a tap goes on.
    click(column('agent').querySelector('[role=radio][aria-label="Codex"]'));
    expect(open()).toBe('agent');
    tap(column('agent').querySelector('[role=radio][aria-label="Codex"]'));
    expect(open()).toBe('how');
    expect(chosen('agent')).toBe('Codex');
    click([...column('how').querySelectorAll('[data-setting=effort] [role=radio]')].find((r) => r.textContent === 'high'));
    click(win().querySelector('[data-start-card=skip-permissions]'));
    click([...document.querySelectorAll('[role=dialog] button')].find((b) => b.textContent === t('start-permission-skip-yes')));
    click(head('where'));
    expect(open()).toBe('where');
    expect(column('how').querySelector('[data-start-chosen] strong')?.textContent).toContain(t('start-summary-skips'));
    expect(chosen('how')).toContain('high');
  });

  it('keeps the folder open while it needs an answer, and says so when it is closed', async () => {
    await render({ inspect: async (_n, path) => ({ path, projectId: 'p', previousProjectId: 'before', gitRoot: path, branch: 'main', portable: false }) });
    click(useFolder()); await flush();
    expect(open()).toBe('where');
    click(head('agent'));
    expect(chosen('where')).toContain(t('start-step-unanswered'));
    const start = () => [...win().querySelectorAll('button')].find((b) => b.textContent === 'Start') as HTMLButtonElement;
    expect(start().disabled).toBe(true);
    click(head('where'));
    click([...column('where').querySelectorAll('label')].find((l) => l.textContent === t('start-identity-change'))?.querySelector('input'));
    expect(open()).toBe('agent');
    expect(start().disabled).toBe(false);
  });

  it('says that a plain folder has become a Git checkout, and the general sentence for any other change', async () => {
    const at = (previousProjectId: string, gitRoot: string) => render({ inspect: async (_n, path) => ({ path, projectId: 'p', previousProjectId, gitRoot, branch: '', portable: false }) });
    await at('folder:n1:/work', '/work');
    click(useFolder()); await flush();
    expect(column('where').textContent).toContain(t('start-identity-now-git'));
    expect(column('where').textContent).not.toContain(t('start-identity-explain'));
    for (const [before, git] of [['github.com/a/b#1', '/work'], ['folder:n1:/work', '']] as [string, string][]) {
      act(() => root.unmount()); root = createRoot(host);
      await at(before, git);
      click(useFolder()); await flush();
      expect(column('where').textContent).toContain(t('start-identity-explain'));
    }
  });
});

describe('the start window, its machines', () => {
  it('are side by side while they fit, else in a list by system, name and running agents', async () => {
    await render({ machines: [machine('n1', 'laptop'), machine('n2', 'mini', 'macos')] });
    expect(column('where').querySelectorAll('[role=radiogroup][aria-label="Machine"] [role=radio]')).toHaveLength(2);
    act(() => root.unmount()); root = createRoot(host);
    const loadKinds = vi.fn(async () => KINDS);
    await render({ loadKinds, machines: [machine('n1', 'laptop'), machine('n2', 'mini', 'macos'), machine('n3', 'box'), machine('n4', 'office', 'windows')] });
    const field = () => column('where').querySelector('[role=combobox][aria-label="Machine"]') as HTMLButtonElement;
    const key = (k: string) => act(() => { field().dispatchEvent(new KeyboardEvent('keydown', { key: k, bubbles: true, cancelable: true })); });
    click(field());
    expect([...win().querySelectorAll('[role=option]')].map((o) => o.textContent)).toEqual(['laptop', `mini${t('machine-agents', { count: 2 })}`, 'box', 'office']);
    // Escape closes the list alone; a letter and Enter choose.
    key('Escape');
    expect(win().querySelector('[role=listbox]')).toBeNull();
    expect(win()).not.toBeNull();
    key('ArrowDown'); key('o'); key('Enter'); await flush();
    expect(field().dataset.value).toBe('n4');
    expect(loadKinds).toHaveBeenLastCalledWith('n4');
  });
});

describe('the start window and a touch keyboard', () => {
  const view = Object.assign(new EventTarget(), { width: 390, height: 700, offsetTop: 0, scale: 1 });
  const change = (next: Partial<{ width: number; height: number; offsetTop: number; scale: number }>) => act(() => { Object.assign(view, next); view.dispatchEvent(new Event('resize')); });
  const room = () => (win().dataset.keyboard ? [win().style.getPropertyValue('--start-top'), win().style.getPropertyValue('--start-room')] : undefined);

  it('keeps to what the keyboard leaves; a browser bar, a turned phone and a pinch are not one', async () => {
    vi.stubGlobal('visualViewport', view);
    await render();
    expect(room()).toBeUndefined();
    change({ height: 620 });
    expect(room()).toBeUndefined();
    change({ height: 380, offsetTop: 40 });
    expect(room()).toEqual(['40px', '380px']);
    change({ height: 700, offsetTop: 0 });
    expect(room()).toBeUndefined();
    change({ width: 195, height: 350, scale: 2 });
    expect(room()).toBeUndefined();
    change({ width: 700, height: 390, scale: 1 });
    expect(room()).toBeUndefined();
  });
});
