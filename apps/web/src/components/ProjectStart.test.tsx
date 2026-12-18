// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import type { DirectoryInfo } from '../net/directory';
import { rememberProjectStart, STORAGE_KEY, usualStartOf } from '../net/projectStart';
import type { SidebarProject } from '../net/sidebarProjects';
import type { MachineModel } from '../net/view';
import { ProjectPlus, ProjectStartNotes, startMenuItems, useProjectStarter, type ProjectStarter, type ProjectStarting } from './ProjectStart';
import type { KindChoice } from './StartAgent';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
let seq = 0;
let id: string;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); id = `github.com/o/web-${++seq}`; });
afterEach(() => { act(() => root.unmount()); host.remove(); document.body.replaceChildren(); });

const machine = (id: string, online = true): MachineModel => ({ id, name: id === 'laptop' ? 'Laptop' : 'Build', os: 'linux', online, agentsRunning: 0, lastSeenMs: 0 });
const row = (over: Partial<SidebarProject> = {}): SidebarProject => ({ key: id, name: 'web-shop', agents: [], pinned: true, kept: true, folders: [], ...over });
const kinds: KindChoice[] = [
  { kind: 'claude-code', name: 'Claude Code', installed: true },
  { kind: 'codex', name: 'Codex', installed: false },
  { kind: 'shell', name: 'Shell', installed: true },
];
const flush = () => act(async () => { for (let i = 0; i < 6; i++) await Promise.resolve(); });

function starting(over: Partial<ProjectStarting> = {}, online = { laptop: true, build: true }): ProjectStarting {
  return {
    machines: [machine('laptop', online.laptop), machine('build', online.build)],
    known: [{ node: 'laptop', projectId: id, label: 'web-shop', path: '/home/a/web' }, { node: 'build', projectId: id, label: 'web-shop', path: '/srv/web' }],
    inspect: vi.fn(async (_node: string, path: string): Promise<DirectoryInfo> => ({ path, projectId: id, gitRoot: path, branch: 'main', portable: true })),
    loadKinds: vi.fn(async () => kinds),
    launch: vi.fn(async () => ({ agentId: 'a7' })),
    openStart: vi.fn(),
    ...over,
  };
}

let starter: ProjectStarter | undefined;
function Harness({ s, fleet = [], r }: { s: ProjectStarting; fleet?: AgentTileModel[]; r: SidebarProject }) {
  starter = useProjectStarter(s, fleet);
  return <div>
    <ProjectPlus row={r} starter={starter} machines={s.machines} />
    <ProjectStartNotes row={r} starter={starter} machines={s.machines} />
  </div>;
}
const plus = () => host.querySelector('[data-project-plus]') as HTMLButtonElement;
const card = () => host.querySelector('[data-project-starting]') as HTMLElement | null;

describe('docs/ux/sidebar-projects.md: + on a project row', () => {
  it('starts the usual agent at once on its machine, shows it starting, and keeps it as the usual one', async () => {
    rememberProjectStart(id, { node: 'laptop', kind: 'claude-code', path: '/home/a/old' });
    const s = starting();
    const r = row();
    act(() => root.render(<Harness s={s} r={r} />));
    expect(plus().dataset.projectPlus).toBe('start');
    act(() => plus().click());
    expect(card()?.dataset.projectStarting).toBe('starting');
    expect(plus().disabled).toBe(true);
    await flush();
    // The folder the machine reports now, not the remembered one; Ask before acting is the launch's own default.
    expect(s.inspect).toHaveBeenCalledWith('laptop', '/home/a/web', false);
    expect(s.launch).toHaveBeenCalledWith('laptop', expect.objectContaining({ projectId: id }), 'claude-code', []);
    expect(s.openStart).not.toHaveBeenCalled();
    expect(usualStartOf(id)).toMatchObject({ node: 'laptop', kind: 'claude-code', path: '/home/a/web' });
    expect(card()).not.toBeNull();
    // The card goes when the agent is in the list.
    const agent = { id: 'laptop/a7' } as AgentTileModel;
    act(() => root.render(<Harness s={s} r={r} fleet={[agent]} />));
    expect(card()).toBeNull();
  });

  it('starts the saved agent when an older machine still reports the repository’s former id', async () => {
    const old = 'github.com/ersinkoc/agora#start-root';
    const current = 'github.com/agorawing/agora#start-root';
    rememberProjectStart(id, { node: 'laptop', kind: 'claude-code', path: '/old' });
    const saved = JSON.parse(localStorage.getItem(STORAGE_KEY)!);
    localStorage.setItem(STORAGE_KEY, JSON.stringify({
      ...saved, [old]: { node: 'laptop', kind: 'claude-code', path: '/old', at: 1 },
    }));
    const s = starting({
      known: [{ node: 'laptop', projectId: old, label: 'web-shop', path: '/new' }],
      inspect: vi.fn(async (_node: string, path: string): Promise<DirectoryInfo> =>
        ({ path, projectId: old, gitRoot: path, branch: 'main', portable: false })),
    });

    act(() => root.render(<Harness s={s} r={row({ key: current })} />));
    expect(plus().dataset.projectPlus).toBe('start');
    act(() => plus().click());
    await flush();
    expect(s.launch).toHaveBeenCalledWith('laptop', expect.objectContaining({ projectId: old, path: '/new' }), 'claude-code', []);
    expect(s.openStart).not.toHaveBeenCalled();
    expect(usualStartOf(current)?.path).toBe('/new');
  });

  it('opens the start window, filled in, the first time in a project', async () => {
    const s = starting({}, { laptop: false, build: true });
    act(() => root.render(<Harness s={s} r={row()} />));
    expect(plus().dataset.projectPlus).toBe('window');
    act(() => plus().click());
    expect(s.openStart).toHaveBeenCalledWith({ node: 'build', path: '/srv/web' });
    expect(s.launch).not.toHaveBeenCalled();
  });

  it('opens the start window instead when the folder is another project now, or the kind is gone', async () => {
    rememberProjectStart(id, { node: 'laptop', kind: 'claude-code', path: '/home/a/web' });
    const other = starting({ inspect: vi.fn(async (_n: string, path: string) => ({ path, projectId: 'github.com/o/other', gitRoot: path, branch: 'main', portable: true })) });
    act(() => root.render(<Harness s={other} r={row()} />));
    act(() => plus().click());
    await flush();
    expect(other.openStart).toHaveBeenCalledWith({ node: 'laptop', path: '/home/a/web', kind: 'claude-code' });
    expect(other.launch).not.toHaveBeenCalled();
    expect(card()).toBeNull();

    rememberProjectStart(id, { node: 'laptop', kind: 'codex', path: '/home/a/web' });
    const gone = starting();
    act(() => root.render(<Harness s={gone} r={row()} />));
    act(() => plus().click());
    await flush();
    expect(gone.openStart).toHaveBeenCalledWith({ node: 'laptop', path: '/home/a/web', kind: 'codex' });
    expect(gone.launch).not.toHaveBeenCalled();
  });

  it('says why a start did not go through, until it is put away', async () => {
    rememberProjectStart(id, { node: 'laptop', kind: 'claude-code', path: '/home/a/web' });
    const s = starting({ launch: vi.fn(async () => ({ failure: 'agent.spawn_failed' })) });
    act(() => root.render(<Harness s={s} r={row()} />));
    act(() => plus().click());
    await flush();
    expect(card()?.dataset.projectStarting).toBe('failed');
    expect(card()?.getAttribute('role')).toBe('alert');
    expect(plus().disabled).toBe(false);
    act(() => (card()?.querySelector('button') as HTMLButtonElement).click());
    expect(card()).toBeNull();
    expect(usualStartOf(id)?.at).toBeGreaterThan(0); // still the remembered one: a failed start changes nothing
  });

  it('uses another online machine when the usual one is offline, says so, and is off when every one is', async () => {
    rememberProjectStart(id, { node: 'build', kind: 'claude-code', path: '/srv/web' });
    const s = starting({}, { laptop: true, build: false });
    act(() => root.render(<Harness s={s} r={row()} />));
    expect(plus().dataset.projectPlus).toBe('start');
    expect(host.querySelector('[data-project-offline]')?.getAttribute('data-project-offline')).toBe('build');
    const off = starting({}, { laptop: false, build: false });
    act(() => root.render(<Harness s={off} r={row()} />));
    expect(plus().dataset.projectPlus).toBe('off');
    expect(plus().disabled).toBe(true);
  });
});

describe('docs/ux/sidebar-projects.md: the start entries of a project\'s menu', () => {
  it('lists the usual machine\'s kinds (the usual one ticked, a missing one dimmed), the machines with their own kinds, and More options', async () => {
    rememberProjectStart(id, { node: 'laptop', kind: 'claude-code', path: '/home/a/web' });
    const s = starting();
    const r = row();
    act(() => root.render(<Harness s={s} r={r} />));
    let items = startMenuItems(r, starter!, s.machines);
    expect(items[1]?.disabled).toBe(true); // the kinds are on their way
    await flush();
    expect(s.loadKinds).toHaveBeenCalledWith('laptop');
    expect(s.loadKinds).toHaveBeenCalledWith('build');
    items = startMenuItems(r, starter!, s.machines);
    const byLabel = (list: typeof items, l: string) => list.find((i) => i.label === l);
    expect(byLabel(items, 'Claude Code')).toMatchObject({ checked: true, disabled: false });
    expect(byLabel(items, 'Codex')).toMatchObject({ checked: false, disabled: true });
    expect(items.findIndex((i) => i.label === 'Claude Code')).toBeLessThan(items.findIndex((i) => i.label === 'Codex'));
    expect(byLabel(items, 'Shell')).toBeUndefined();
    expect(byLabel(items, 'Laptop')).toMatchObject({ checked: true });
    const build = byLabel(items, 'Build');
    expect(build?.checked).toBe(false);
    byLabel(build?.items ?? [], 'Claude Code')?.run?.();
    await flush();
    expect(s.launch).toHaveBeenCalledWith('build', expect.objectContaining({ path: '/srv/web' }), 'claude-code', []);
    items.at(-1)?.run?.();
    expect(s.openStart).toHaveBeenCalledWith({ node: 'laptop', path: '/home/a/web' });
  });

  it('says the project\'s machines are offline instead of listing kinds', () => {
    const s = starting({}, { laptop: false, build: false });
    const r = row();
    act(() => root.render(<Harness s={s} r={r} />));
    const items = startMenuItems(r, starter!, s.machines);
    expect(items[1]?.disabled).toBe(true);
    expect(items.filter((i) => i.run && !i.disabled).map((i) => i.run !== undefined)).toHaveLength(1); // More options… only
    expect(s.loadKinds).not.toHaveBeenCalled();
  });

  it('does not open the start window after unmount if inspect rejects while in flight (F516905)', async () => {
    rememberProjectStart(id, { node: 'laptop', kind: 'claude-code', path: '/home/a/web' });
    let rejectInspect!: (e: unknown) => void;
    const s = starting({
      inspect: vi.fn(() => new Promise<DirectoryInfo>((_res, rej) => { rejectInspect = rej; })),
    });
    act(() => root.render(<Harness s={s} r={row()} />));
    act(() => plus().click());
    act(() => root.unmount());
    rejectInspect(new Error('offline'));
    await flush();
    expect(s.openStart).not.toHaveBeenCalled();
  });

  it('quick-starts when inspected projectId differs by case or .git suffix', async () => {
    id = 'github.com/org/repo#1';
    rememberProjectStart(id, { node: 'laptop', kind: 'claude-code', path: '/home/a/web' });
    const s = starting({
      inspect: vi.fn(async (_node: string, path: string): Promise<DirectoryInfo> => ({
        path, projectId: 'github.com/Org/Repo.git#1', gitRoot: path, branch: 'main', portable: true,
      })),
    });
    act(() => root.render(<Harness s={s} r={row()} />));
    act(() => plus().click());
    await flush();
    expect(s.launch).toHaveBeenCalledTimes(1);
    expect(s.openStart).not.toHaveBeenCalled();
  });
});
