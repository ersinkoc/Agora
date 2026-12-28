import { useMemo, useState } from 'react';
// @vitest-environment jsdom
// t-10886: the Board place opens a task the palette (or a number in text) asked for, on a quiet project too, and lets go of an ask for a
// board it cannot show, so it never opens on a later visit.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import { demoAgents, demoApprovals, demoBoards, demoMachines } from '../fixtures';
import type { PanelState } from '../layout/panels';
import type { HostActions } from '../layout/builtinPanels';
import type { BoardEditApi } from '../net/boardEdit';
import { boardKey, type BoardModel, type MachineModel } from '../net/view';
import { BoardEditContext } from '../components/boardContexts';
import { askOpenTask, takeOpenTask, usePendingOpenTask } from '../components/boardQuery';
import { PLACES } from './places';
import type { PlaceProps } from './place';
import { preloadBoard } from './DeferredBoard';

// A project's pages come on their own (t-15604): in before the first draw, as once the window is idle.
beforeAll(preloadBoard);

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const quietBoard: BoardModel = { projectId: 'demo-quiet', project: 'quiet-repo', shared: true, folders: [{ nodeId: 'offline-node', machine: 'off', path: '/q' }],
  tasks: [{ id: 'demo-quiet/t-70', taskId: 't-70', title: 'An old finished task', status: 'done', owner: '' }], leases: [] };
const boards = [...demoBoards.map((b) => ({ ...b, shared: true })), quietBoard];
const state = (): PanelState => ({
  fleet: demoAgents, machines: demoMachines as MachineModel[], approvals: demoApprovals, attention: [], changed: [], messages: [], boards,
  projects: [], now: 0, link: 'live',
});
const place = PLACES.find((p) => p.id === 'board');
if (!place?.Main || !place.Second) throw new Error('no Board place');
const { Main, Second } = place;

let host: HTMLElement;
let root: Root;
let pending: ReturnType<typeof usePendingOpenTask>;
function Pending() { pending = usePendingOpenTask(); return null; }
beforeEach(() => {
  setLanguage('en');
  localStorage.clear();
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  document.body.replaceChildren();
  localStorage.clear();
  takeOpenTask();
});

const api = { read: vi.fn(() => new Promise(() => {})) } as unknown as BoardEditApi;
const props = (item: string, section = 'columns'): PlaceProps => ({
  state: state(), sources: {}, actions: {} as HostActions, nav: { place: 'board', item, section, go: vi.fn() },
  host: { workspace: () => null, panel: () => null, agentList: () => null },
});
function useTestNav(initial: PlaceProps['nav']): PlaceProps['nav'] {
  const [at, setAt] = useState(initial);
  const go = useMemo((): PlaceProps['nav']['go'] => (place, item, replace, section) => {
    initial.go(place, item, replace, section);
    setAt((current) => ({ ...current, place, item, section }));
  }, [initial]);
  return { ...at, go };
}
function Project({ p }: { p: PlaceProps }) {
  const nav = useTestNav(p.nav);
  return <><aside className="shell-side"><Second {...p} nav={nav} /></aside><main><Main {...p} nav={nav} /></main><Pending /></>;
}
const draw = (item: string, section?: string) => act(() => root.render(<BoardEditContext.Provider value={api}>
  <Project p={props(item, section)} />
</BoardEditContext.Provider>));
const title = () => host.querySelector('main .shell-main__title')?.textContent;
const dialog = () => document.querySelector('[role="dialog"]');

describe('the Board place and a task asked for by its number', () => {
  it('shows a quiet project in the main area, as its row in the side list marks it', () => {
    draw('demo-quiet');
    expect(title()).toBe('quiet-repo');
  });

  it('opens the asked task\'s details over its project\'s columns, from another page of the project', () => {
    const login = boards.find((b) => b.projectId === 'demo-login')!;
    const task = login.tasks[0]!;
    draw('demo-login', 'workspaces');
    act(() => askOpenTask(boardKey(login), task.id));
    expect(title()).toBe('login-fix');
    expect(dialog()?.textContent).toContain(task.title);
    expect(pending).toBeUndefined();
  });

  it('opens a task on a quiet project', () => {
    act(() => askOpenTask(boardKey(quietBoard), 'demo-quiet/t-70'));
    draw('demo-quiet');
    expect(dialog()?.textContent).toContain('An old finished task');
  });

  it('lets go of an ask for a board it cannot show', () => {
    act(() => askOpenTask('somebody-else:n9', 'x/t-1'));
    draw('demo-login');
    expect(pending).toBeUndefined();
    expect(dialog()).toBeNull();
  });
});
