// @vitest-environment jsdom
// docs/ux/sidebar-projects.md (t-2306, ADR-0157): the left list grouped by project keeps the person's projects, with or without agents;
// Add a project asks the machine about the folder and only writes the list; Remove from list only writes the list too, asks first while
// agents run (Keep it in focus), and their agents stay under Other agents. A window that may not start agents gets no Add.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import type { MachineModel } from '../net/view';
import { STORAGE_KEY, addProject, projectListSnapshot, resetProjectList } from '../net/projectList';
import { unfoldAll } from '../net/foldedGroups';
import { Explorer } from './Explorer';
import { ProjectAddContext, useProjectRemoval, type ProjectAdding } from './SidebarProjects';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
(globalThis as { ResizeObserver?: unknown }).ResizeObserver = class { observe() {} unobserve() {} disconnect() {} };

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); localStorage.clear(); resetProjectList(); unfoldAll(); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); document.body.replaceChildren(); localStorage.clear(); resetProjectList(); unfoldAll(); });

const agent = (id: string, projectId: string, extra: Partial<AgentTileModel> = {}): AgentTileModel =>
  ({ id: `laptop/${id}`, name: id, kind: 'claude', accent: 'var(--agent-amber)', state: 'idle', machine: 'Laptop', machineId: 'laptop', workspace: `/w/${projectId}`, project: projectId, projectId, preview: '', ...extra });
const machines = [{ id: 'laptop', name: 'Laptop', os: 'linux', online: true, agentsRunning: 1, lastSeenMs: Date.now() }] as MachineModel[];
const noop = () => {};
const adding = (inspect: ProjectAdding['inspect'] = async (_n, path) => ({ path, projectId: `folder:laptop:${path}`, gitRoot: '', branch: '', portable: false })): ProjectAdding =>
  ({ machines, known: [], inspect });
function render(fleet: AgentTileModel[], add?: ProjectAdding, watching?: boolean) {
  act(() => root.render(<ProjectAddContext.Provider value={add}>
    <Explorer by="project" onBy={noop} spread={new Map()} fleet={fleet} machines={machines} open={[]} projects={[]} project="" onProject={noop}
      onToggle={noop} onCollapse={noop} onDismiss={noop} watching={watching} />
  </ProjectAddContext.Provider>));
}
const click = (el: Element | null | undefined) => act(() => (el as HTMLElement | null)?.click());
const groups = () => [...host.querySelectorAll('[data-group]')].map((g) => g.getAttribute('data-group'));
const menuItem = (label: string) => [...document.querySelectorAll<HTMLElement>('[role=menu] [role=menuitem]')].find((b) => b.textContent?.trim() === label);
const typeInto = (input: HTMLInputElement, value: string) => act(() => {
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set?.call(input, value);
  input.dispatchEvent(new Event('input', { bubbles: true }));
});
const settle = () => act(async () => { await Promise.resolve(); await Promise.resolve(); });

describe('the left list by project', () => {
  it('keeps a project with no agents, saying so, with pinned ones under their own heading first', () => {
    addProject('id:docs', 'docs-site', { node: 'laptop', path: '/w/docs' }, true);
    addProject('id:empty', 'empty-one', { node: 'laptop', path: '/w/empty' });
    render([agent('a1', 'id:shop', { startedMs: Date.now() + 1000 })]); // started after the project was added: listed above it
    expect(host.querySelector('h2')?.textContent).toBe('Projects');
    expect(groups()).toEqual(['id:docs', 'id:shop', 'id:empty']);
    expect([...host.querySelectorAll('[data-sidebar-heading]')].map((h) => h.textContent)).toEqual(['Pinned', 'Recent']);
    expect(host.querySelector('[data-group="id:empty"] [data-project-empty]')?.textContent).toBe('No agents yet');
    expect(host.querySelector('[data-group="id:empty"]')?.getAttribute('data-project-kept')).toBe('true');
    expect(host.querySelector('[data-group="id:shop"] [data-project-empty]')).toBeNull();
  });

  it('keeps a folded project folded when the list is drawn anew, and opens a new one', () => {
    const open = () => Object.fromEntries([...host.querySelectorAll('[data-project-row]')].map((e) => [e.getAttribute('data-project-row'), e.getAttribute('aria-expanded')]));
    render([agent('a1', 'id:shop'), agent('b1', 'id:docs')]);
    click(host.querySelector('[data-project-row="id:shop"]'));
    expect(open()).toEqual({ 'id:shop': 'false', 'id:docs': 'true' });
    // Another place and back, or a folded side area: the list goes and comes back.
    act(() => root.unmount());
    root = createRoot(host);
    // An agent started in it, and a project that is new here.
    render([agent('a1', 'id:shop'), agent('a2', 'id:shop', { startedMs: 5 }), agent('b1', 'id:docs'), agent('c1', 'id:new')]);
    expect(open()).toEqual({ 'id:shop': 'false', 'id:docs': 'true', 'id:new': 'true' });
    click(host.querySelector('[data-project-row="id:shop"]'));
    expect(open()['id:shop']).toBe('true');
  });

  it('shows what a search finds in a folded project, and folds it again after', () => {
    render([agent('a1', 'id:shop'), agent('b1', 'id:docs')]);
    const row = () => host.querySelector('[data-project-row="id:shop"]');
    const search = () => host.querySelector<HTMLInputElement>('input[type=search]')!;
    click(row());
    expect(host.querySelector('[data-agent-row="laptop/a1"]')).toBeNull();
    typeInto(search(), 'a1');
    expect(host.querySelector('[data-agent-row="laptop/a1"]')).not.toBeNull();
    click(row()); // folded for this search only
    expect(row()?.getAttribute('aria-expanded')).toBe('false');
    click(row());
    typeInto(search(), '');
    expect(row()?.getAttribute('aria-expanded')).toBe('false');
  });

  it('pins from the project\'s menu, and the search keeps a project by its name', () => {
    addProject('id:empty', 'empty-one', { node: 'laptop', path: '/w/empty' });
    render([agent('a1', 'id:shop')]);
    expect(host.querySelector('[data-sidebar-heading]')).toBeNull(); // no Pinned, no headings
    click(host.querySelector('[data-group="id:empty"] button[aria-label="Actions for empty-one"]'));
    click(menuItem('Pin to the top'));
    expect(projectListSnapshot().get('id:empty')?.pinned).toBe(true);
    expect(groups()).toEqual(['id:empty', 'id:shop']);
    typeInto(host.querySelector<HTMLInputElement>('input[type=search]')!, 'EMPTY');
    expect(groups()).toEqual(['id:empty']);
  });

  it('removes a project with no agent at once, writes only the mark, and Undo brings it back as it was', () => {
    addProject('id:empty', 'empty-one', { node: 'laptop', path: '/w/empty' }, true);
    const before = projectListSnapshot().get('id:empty');
    render([]);
    click(host.querySelector('[data-group="id:empty"] button[aria-label="Actions for empty-one"]'));
    click(menuItem('Remove from list'));
    expect(document.querySelector('[data-project-remove]')).toBeNull(); // nothing runs there: no question
    expect(groups()).toEqual([]);
    expect(JSON.parse(localStorage.getItem(STORAGE_KEY) ?? '{}').projects['id:empty']).toMatchObject({ removed: true });
    expect(host.querySelector('[data-project-removed]')?.textContent).toContain('Removed empty-one');
    click([...host.querySelectorAll<HTMLButtonElement>('[data-project-removed] button')].find((b) => b.textContent === 'Undo'));
    expect(groups()).toEqual(['id:empty']);
    expect(projectListSnapshot().get('id:empty')).toMatchObject({ name: before?.name, folders: before?.folders, pinned: true });
    expect(host.querySelector('[data-project-removed]')).toBeNull();
  });

  it('Undo of a project no agent runs in, one the list never kept, brings it back with its name, not its id (t-10945)', () => {
    function Probe() {
      const removal = useProjectRemoval(() => 0);
      return <div>{removal.line}<button data-probe type="button" onClick={() => removal.ask({ key: 'id:44444444-4444-4444-8444-444444444444', name: 'docs' })}>x</button></div>;
    }
    act(() => root.render(<Probe />));
    click(host.querySelector('[data-probe]'));
    click([...host.querySelectorAll<HTMLButtonElement>('[data-project-removed] button')].find((b) => b.textContent === 'Undo'));
    const kept = projectListSnapshot().get('id:44444444-4444-4444-8444-444444444444');
    expect(kept).toMatchObject({ name: 'docs' });
    expect(kept).not.toHaveProperty('removed');
    // Grouped by project the list now names it by that name, with no agent in it.
    render([]);
    expect(host.textContent).toContain('docs');
    expect(host.textContent).not.toContain('id:4444');
  });

  it('asks first while agents run in it, Keep it in focus; removed, its agents stay under Other agents', async () => {
    addProject('id:shop', 'web-shop', { node: 'laptop', path: '/w/shop' });
    const fleet = [agent('a1', 'id:shop', { state: 'working' }), agent('a2', 'id:other')];
    render(fleet);
    const openMenu = () => { click(host.querySelector('[data-group="id:shop"] button[aria-label="Actions for web-shop"]')); click(menuItem('Remove from list')); };
    openMenu();
    const dialog = document.querySelector('[data-project-remove]');
    expect(dialog?.textContent).toContain('Remove web-shop from your list?');
    expect(document.activeElement?.textContent).toBe('Keep it');
    click(document.activeElement);
    expect(document.querySelector('[data-project-remove]')).toBeNull();
    expect(projectListSnapshot().get('id:shop')?.removed).toBeUndefined();
    openMenu();
    click([...document.querySelectorAll<HTMLButtonElement>('[data-project-remove] button')].find((b) => b.textContent === 'Remove from list'));
    expect(projectListSnapshot().get('id:shop')?.removed).toBe(true);
    expect(groups()).toEqual(['id:other']);
    await vi.waitFor(() => expect(document.activeElement).toBe(host.querySelector('[data-project-removed] button')));
    const other = host.querySelector('[data-sidebar-other]');
    expect(other?.getAttribute('aria-label')).toBe('Other agents');
    expect(other?.textContent).toContain('a1');
  });

  it('protects unsaved folder text across Escape until cleared', () => {
    const api = adding(vi.fn());
    render([], api);
    const open = () => click(host.querySelector('[data-project-add-open="header"]'));
    const field = () => document.querySelector<HTMLInputElement>('[data-project-add] input[aria-label="Working folder"]')!;
    const escape = () => act(() => { field().dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })); });
    open();
    typeInto(field(), '/home/a/My Docs');
    escape();
    expect(field()).toBeNull();
    open();
    expect(field().value).toBe('/home/a/My Docs');
    typeInto(field(), '');
    escape();
    open();
    expect(field().value).toBe('');
    expect(api.inspect).not.toHaveBeenCalled();
  });

  it('adds a project from a typed folder: the machine is asked without making an identity, and only the list changes', async () => {
    const inspect = vi.fn(adding().inspect);
    render([], adding(inspect));
    expect(host.querySelectorAll('[data-project-add-open]').length).toBe(2); // the header's folder button and the foot's
    click(host.querySelector('[data-project-add-open="header"]'));
    const confirm = () => document.querySelector<HTMLButtonElement>('[data-project-add-confirm]');
    expect(confirm()?.disabled).toBe(true);
    typeInto(document.querySelector<HTMLInputElement>('[data-project-add] input[aria-label="Working folder"]')!, '/home/a/My Docs');
    click([...document.querySelectorAll<HTMLButtonElement>('[data-project-add] button')].find((b) => b.textContent === 'Use this folder'));
    await settle();
    expect(inspect).toHaveBeenCalledWith('laptop', '/home/a/My Docs', false);
    expect(document.querySelector('[data-project-add-chosen]')?.textContent).toContain('/home/a/My Docs');
    click([...document.querySelectorAll<HTMLInputElement>('[data-project-add] input[type=checkbox]')][0]);
    click(confirm());
    expect(document.querySelector('[data-project-add]')).toBeNull();
    expect(projectListSnapshot().get('folder:laptop:/home/a/My Docs')).toMatchObject({ name: 'My Docs', pinned: true, folders: [{ node: 'laptop', path: '/home/a/My Docs' }] });
    expect(groups()).toEqual(['folder:laptop:/home/a/My Docs']);
  });

  it('says the machine\'s refusal in words and adds nothing', async () => {
    render([], adding(async () => { throw { code: 'directory.path' }; }));
    click(host.querySelector('[data-project-add-open="foot"]'));
    typeInto(document.querySelector<HTMLInputElement>('[data-project-add] input[aria-label="Working folder"]')!, '/nope');
    click([...document.querySelectorAll<HTMLButtonElement>('[data-project-add] button')].find((b) => b.textContent === 'Use this folder'));
    await settle();
    expect(document.querySelector('[data-project-add] [role=alert]')?.textContent).toBeTruthy();
    expect(document.querySelector<HTMLButtonElement>('[data-project-add-confirm]')?.disabled).toBe(true);
    expect(projectListSnapshot().size).toBe(0);
  });

  it('gives no Add where this window may not start agents, nor to a viewer', () => {
    render([agent('a1', 'id:shop')]);
    expect(host.querySelector('[data-project-add-open]')).toBeNull();
    render([agent('a1', 'id:shop')], adding(), true);
    expect(host.querySelector('[data-project-add-open]')).toBeNull();
  });

  it('offers Pin and Remove for local: projects whose machine gave no project id', () => {
    render([agent('a1', '', { projectId: undefined, project: undefined, workspace: '/w/loose' })]);
    const [key] = groups();
    expect(key?.startsWith('local:')).toBe(true);
    click(host.querySelector(`[data-group="${key}"] button[aria-haspopup=menu]`));
    expect(menuItem('Remove from list')).toBeTruthy();
    expect(menuItem('Pin to the top')).toBeTruthy();
    click(menuItem('Remove from list'));
    click([...document.querySelectorAll('[data-project-remove] button')].find((b) => b.textContent === 'Remove from list'));
    expect(projectListSnapshot().get(key!)?.removed).toBe(true);
  });
});
