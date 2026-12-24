// @vitest-environment jsdom
// ADR-0156 slice 1 (t-2286): "Plan limits…" in a project's ⋯ menu: shown only where the hub offers it, reads what is kept, says who sees
// what before sharing is turned on, keeps the routes in force, refuses a word that is not a route, and says why the hub refused.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import { setProjectQuotaAccess, type ProjectQuota, type ProjectQuotaAccess } from '../net/projectQuota';
import { CommandError } from '../net/live';
import { ProjectQuotaDialog } from './ProjectQuota';
import { ProjectMenu } from './SidebarProjects';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); setProjectQuotaAccess(undefined); document.body.replaceChildren(); });

const dialog = () => document.querySelector('[data-project-quota]') as HTMLElement | null;
const button = (text: string) => [...document.querySelectorAll('button')].find((b) => b.textContent?.trim() === text);
const toggle = () => document.querySelector('[data-project-quota] [role="switch"]') as HTMLButtonElement;
const routesInput = () => document.querySelector('[data-project-quota] input') as HTMLInputElement;
const flush = () => act(async () => { for (let i = 0; i < 4; i++) await Promise.resolve(); });
const type = (el: HTMLInputElement, value: string) => act(() => {
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set?.call(el, value);
  el.dispatchEvent(new Event('input', { bubbles: true }));
});
const kept = (over: Partial<ProjectQuota> = {}): ProjectQuota => ({ share: false, routes: [], signedBy: '', signedAt: 0, ...over });

describe('a project\'s plan limit settings (ADR-0156 slice 1, t-2286)', () => {
  it('protects unsaved routes on Escape until discarded', async () => {
    const close = vi.fn();
    const access: ProjectQuotaAccess = { get: async () => kept(), set: vi.fn() };
    act(() => root.render(<ProjectQuotaDialog access={access} projectId="p1" name="Project" onClose={close} />));
    await flush();
    type(routesInput(), 'team-max');
    act(() => { routesInput().dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })); });
    expect(close).not.toHaveBeenCalled();
    act(() => button('Keep editing')!.click());
    expect(routesInput().value).toBe('team-max');
    act(() => button(t('start-cancel'))!.click());
    act(() => button('Discard changes')!.click());
    expect(close).toHaveBeenCalledTimes(1);
    expect(access.set).not.toHaveBeenCalled();
  });

  it('is in the project menu only while the hub offers it to this window', async () => {
    const row = { key: 'p1', name: 'Agora', agents: [], pinned: false, kept: true, folders: [] };
    act(() => root.render(<ProjectMenu row={row} onRemove={() => undefined} />));
    const open = () => act(() => { (host.querySelector('button') as HTMLButtonElement).dispatchEvent(new PointerEvent('pointerdown', { bubbles: true })); (host.querySelector('button') as HTMLButtonElement).click(); });
    open();
    expect(document.body.textContent).not.toContain(t('project-quota-menu'));
    act(() => root.render(<></>));
    act(() => setProjectQuotaAccess({ get: vi.fn(async () => kept()), set: vi.fn() }));
    act(() => root.render(<ProjectMenu row={row} onRemove={() => undefined} />));
    open();
    expect(document.body.textContent).toContain(t('project-quota-menu'));
  });

  it('reads what is kept, says who sees what before turning it on, and keeps the routes in force', async () => {
    const set = vi.fn(async (_p: string, share: boolean, routes: readonly string[]) => kept({ share, routes: [...routes].sort(), signedBy: 'web-1', signedAt: 9 }));
    const access: ProjectQuotaAccess = { get: vi.fn(async () => kept({ routes: ['team-max'] })), set };
    act(() => root.render(<ProjectQuotaDialog access={access} projectId="p1" name="Agora" onClose={() => undefined} />));
    expect(dialog()?.textContent).toContain(t('project-quota-loading'));
    await flush();
    expect(access.get).toHaveBeenCalledWith('p1');
    expect(toggle().getAttribute('aria-checked')).toBe('false');
    expect(routesInput().value).toBe('team-max');
    expect(button(t('project-quota-save'))?.disabled).toBe(true);
    expect(dialog()?.textContent).not.toContain(t('project-quota-disclosure-title'));
    act(() => toggle().click());
    expect(dialog()?.textContent).toContain(t('project-quota-disclosure-title'));
    expect(set).not.toHaveBeenCalled();
    await act(async () => { button(t('project-quota-save'))?.click(); });
    await flush();
    expect(set).toHaveBeenCalledWith('p1', true, ['team-max']);
    expect(dialog()?.textContent).toContain(t('project-quota-saved'));
    // Kept on now: the disclosure was for turning it on.
    expect(dialog()?.textContent).not.toContain(t('project-quota-disclosure-title'));
  });

  it('reads again on Save and signs nothing over a change made elsewhere since it opened, showing that change instead', async () => {
    const get = vi.fn(async () => kept({ routes: ['team-max'], signedAt: 5 }));
    const set = vi.fn();
    act(() => root.render(<ProjectQuotaDialog access={{ get, set }} projectId="p1" name="Agora" onClose={() => undefined} />));
    await flush();
    act(() => toggle().click());
    // Meanwhile another window (or the CLI) turned it on with other routes.
    get.mockImplementation(async () => kept({ share: true, routes: ['solo'], signedBy: 'tui-1', signedAt: 7 }));
    await act(async () => { button(t('project-quota-save'))?.click(); });
    await flush();
    expect(get).toHaveBeenCalledTimes(2);
    expect(set).not.toHaveBeenCalled();
    expect(dialog()?.querySelector('[role="alert"]')?.textContent).toContain(t('project-quota-failed-changed'));
    expect(toggle().getAttribute('aria-checked')).toBe('true');
    expect(routesInput().value).toBe('solo');
    expect(button(t('project-quota-save'))?.disabled).toBe(true);
  });

  it('refuses a word that is not a route before anything is signed', async () => {
    const access: ProjectQuotaAccess = { get: vi.fn(async () => kept({ share: true })), set: vi.fn() };
    act(() => root.render(<ProjectQuotaDialog access={access} projectId="p1" name="Agora" onClose={() => undefined} />));
    await flush();
    await type(routesInput(), 'team-max Team');
    expect(dialog()?.textContent).toContain(t('project-quota-routes-wrong', { list: 'Team', count: 1 }));
    expect(button(t('project-quota-save'))?.disabled).toBe(true);
    await type(routesInput(), 'team-max laptop/claude-code');
    expect(button(t('project-quota-save'))?.disabled).toBe(false);
  });

  it('says why the hub refused, and changes nothing', async () => {
    const access: ProjectQuotaAccess = { get: vi.fn(async () => kept()), set: vi.fn(async () => { throw new CommandError('approval.signature_invalid', { approval_id: 'quota_project' }); }) };
    act(() => root.render(<ProjectQuotaDialog access={access} projectId="p1" name="Agora" onClose={() => undefined} />));
    await flush();
    act(() => toggle().click());
    await act(async () => { button(t('project-quota-save'))?.click(); });
    await flush();
    expect(dialog()?.querySelector('[role="alert"]')?.textContent).toContain(t('project-quota-failed-untrusted'));
    expect(toggle().getAttribute('aria-checked')).toBe('true');
    // A read the hub refused says so instead of a switch.
    act(() => root.render(<></>));
    const refused: ProjectQuotaAccess = { get: vi.fn(async () => { throw new CommandError('auth.forbidden'); }), set: vi.fn() };
    act(() => root.render(<ProjectQuotaDialog access={refused} projectId="p1" name="Agora" onClose={() => undefined} />));
    await flush();
    expect(dialog()?.textContent).toContain(t('project-quota-failed-forbidden'));
    expect(toggle()).toBeNull();
  });

  it('resets state and ignores stale save() results when projectId changes', async () => {
    let resolveSet!: (v: ProjectQuota) => void;
    const p1Set = new Promise<ProjectQuota>((res) => { resolveSet = res; });
    const access: ProjectQuotaAccess = {
      get: vi.fn(async (p) => kept({ share: false, routes: [p === 'p1' ? 'r1' : 'r2'], signedAt: p === 'p1' ? 1 : 10 })),
      set: vi.fn(() => p1Set),
    };
    act(() => root.render(<ProjectQuotaDialog access={access} projectId="p1" name="P1" onClose={() => undefined} />));
    await flush();
    act(() => toggle().click());
    await act(async () => { button(t('project-quota-save'))?.click(); });

    act(() => root.render(<ProjectQuotaDialog access={access} projectId="p2" name="P2" onClose={() => undefined} />));
    await flush();

    await act(async () => { resolveSet(kept({ share: true, routes: ['r1'], signedAt: 2 })); });
    await flush();
    expect(routesInput().value).toBe('r2');
    expect(dialog()?.textContent).not.toContain(t('project-quota-saved'));
  });
});
