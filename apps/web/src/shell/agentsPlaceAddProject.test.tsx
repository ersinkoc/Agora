// @vitest-environment jsdom
// t-17932: Add a project sits beside Start an agent in the Agents list head, opens the same AddProjectDialog, and hides for viewers/watching windows.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import { ProjectAddContext, type ProjectAdding } from '../components/SidebarProjects';
import type { GroupBy } from '../net/fleet';
import { saveGroupBy } from '../net/fleetPrefs';
import { Icon } from '../components/Icon';
import { LUCIDE } from '../components/iconSet';
import { agentsPlace } from './AgentsPlace';
import type { PlaceProps } from './place';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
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
});

const adding = {
  machines: [],
  known: [],
  inspect: async () => ({ path: '', isGit: false, entries: [] }),
  browse: async () => ({ path: '', entries: [] }),
  add: async () => {},
} as unknown as ProjectAdding;

const props = (over: { addProject?: () => void; start?: () => void } = {}): PlaceProps => ({
  state: { fleet: [], machines: [], approvals: [], attention: [], changed: [], messages: [], boards: [], projects: [], now: 0, link: 'live' },
  sources: {},
  nav: { place: 'agents', go: () => {} },
  actions: { start: over.start ?? (() => {}) } as PlaceProps['actions'],
  host: {
    workspace: () => null,
    panel: () => null,
    agentList: () => <div data-stub-list="" />,
    ...(over.addProject ? { addProject: over.addProject } : {}),
  },
});

const Second = agentsPlace.Second!;
const draw = (ctx: ProjectAdding | undefined, p: PlaceProps) => act(() => {
  root.render(<ProjectAddContext.Provider value={ctx}><Second {...p} /></ProjectAddContext.Provider>);
});

describe('AgentsPlace Add a project button (t-17932)', () => {
  it('shows beside Start an agent in every grouping and when the list is empty, and calls host.addProject', () => {
    const onAdd = vi.fn();
    for (const by of ['project', 'machine', 'kind', 'state'] as GroupBy[]) {
      saveGroupBy(by);
      draw(adding, props({ addProject: onAdd }));
      const btn = host.querySelector<HTMLButtonElement>('[data-project-add-open="side"]')!;
      expect(btn).not.toBeNull();
      expect(btn.getAttribute('aria-label')).toBe(t('project-add'));
      expect(btn.title).toBe(t('project-add'));
      expect(btn.className).toContain('kit-btn--sm');
      expect(btn.className).not.toContain('kit-btn--primary');
      expect(btn.querySelector('svg')).not.toBeNull();
      act(() => btn.click());
    }
    expect(onAdd).toHaveBeenCalledTimes(4);
  });

  it('hides when the user cannot add projects (viewer or watching window)', () => {
    draw(undefined, props({ addProject: () => {} }));
    expect(host.querySelector('[data-project-add-open="side"]')).toBeNull();
    draw(adding, props({}));
    expect(host.querySelector('[data-project-add-open="side"]')).toBeNull();
  });

  it('draws a folder with a plus instead of the plain folder icon', () => {
    draw(adding, props({ addProject: () => {} }));
    const btnPaths = [...host.querySelectorAll('[data-project-add-open="side"] svg path')].map((p) => p.getAttribute('d'));
    const plainHost = document.createElement('div');
    const plainRoot = createRoot(plainHost);
    act(() => plainRoot.render(<Icon name="folder" className="size-3.5" />));
    const plainPaths = [...plainHost.querySelectorAll('svg path')].map((p) => p.getAttribute('d'));
    act(() => plainRoot.unmount());
    expect(btnPaths).not.toEqual(plainPaths);
    expect(btnPaths).toEqual(LUCIDE.folderPlus.map(([, a]) => a.d));
    expect(btnPaths.length).toBeGreaterThan(plainPaths.length);
  });
});
