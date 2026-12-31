// @vitest-environment jsdom
// A family of more than twelve rows has a windowed list of its own, which goes with its chunk. Its measured heights must come back with it:
// at the estimate again it pushed everything below it away for a moment, each time a person scrolled back over it.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import { toggleHelperFold, unfoldHelpers } from '../net/helperFolds';
import { chooseListView } from '../net/listView';
import type { MachineModel } from '../net/view';
import { resetProjectList } from '../net/projectList';
import { Explorer } from './Explorer';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
type Watch = { tell: (entries: unknown[]) => void; seen: Set<Element> };
const areas = new Set<Watch>(), sizes = new Set<Watch>();
const observer = (all: Set<Watch>) => class {
  private watch: Watch;
  constructor(tell: Watch['tell']) { this.watch = { tell, seen: new Set() }; all.add(this.watch); }
  observe(el: Element) { this.watch.seen.add(el); }
  unobserve(el: Element) { this.watch.seen.delete(el); }
  disconnect() { all.delete(this.watch); }
};
// What the observers ask for is drawn at the next frame.
let frames: FrameRequestCallback[] = [];
const frame = () => act(() => { for (const f of frames.splice(0)) f(0); });
const tell = (all: Set<Watch>, el: Element, entry: object) => { act(() => { for (const w of [...all]) if (w.seen.has(el)) w.tell([{ target: el, ...entry }]); }); frame(); };
const near = (el: Element, isIntersecting: boolean) => tell(areas, el, { isIntersecting });
const measure = (el: Element, height: number) => tell(sizes, el, { contentRect: { height } });

const base = { machine: 'Laptop', machineId: 'laptop', workspace: '/w/shop', project: 'shop', projectId: 'p-shop', preview: '', accent: 'var(--agent-teal)', kind: 'codex', state: 'working' } as const;
const starter: AgentTileModel = { ...base, id: 'laptop/starter', name: 'Starter' };
const helper = (n: number): AgentTileModel => ({ ...base, id: `laptop/h${n}`, name: `Helper ${n}`, parentId: starter.id, parentName: starter.name });
const fleetOf = (helpers: number) => [starter, ...Array.from({ length: helpers }, (_, i) => helper(i)), ...Array.from({ length: 130 }, (_, i): AgentTileModel => ({ ...base, id: `laptop/a${i}`, name: `Agent ${i}` }))];
const machines = [{ id: 'laptop', name: 'Laptop', os: 'linux', online: true, agentsRunning: 1, lastSeenMs: 0 }] as MachineModel[];
const noop = () => {};
let host: HTMLElement, root: Root, width: number;
const draw = (helpers: number) => act(() => root.render(<Explorer embedded by="project" onBy={noop} spread={new Map()} fleet={fleetOf(helpers)} machines={machines}
  open={[]} current="" projects={[]} project="" onProject={noop} onToggle={noop} onCollapse={noop} onDismiss={noop} />));
const outer = () => host.querySelector('[data-columns] > [data-explorer-spacer="0"]')!;
const inner = () => [...host.querySelectorAll<HTMLElement>('[data-helper-family] [data-explorer-spacer]')];
const pixels = () => inner().map(el => el.style.minBlockSize);
/** The family is seen and measured (12 rows and the rest), then its chunk is scrolled away. */
function seenOnce() {
  near(outer(), true);
  const [first, rest] = inner();
  near(first!, true); near(rest!, true); measure(first!, 940); measure(rest!, 150);
  near(outer(), false);
  expect(inner()).toHaveLength(0);
}

beforeEach(() => {
  localStorage.clear(); resetProjectList(); unfoldHelpers(); setLanguage('en'); areas.clear(); sizes.clear(); width = 900;
  vi.stubGlobal('IntersectionObserver', observer(areas)); vi.stubGlobal('ResizeObserver', observer(sizes));
  frames = []; vi.stubGlobal('requestAnimationFrame', (f: FrameRequestCallback) => frames.push(f));
  vi.stubGlobal('matchMedia', () => ({ matches: false, addEventListener() {}, removeEventListener() {} }));
  vi.spyOn(Element.prototype, 'clientWidth', 'get').mockImplementation(() => width);
  host = document.createElement('div'); host.className = 'shell-side'; document.body.append(host); root = createRoot(host);
  act(() => chooseListView('tiles')); draw(13);
});
afterEach(() => { act(() => root.unmount()); host.remove(); unfoldHelpers(); resetProjectList(); localStorage.clear(); vi.restoreAllMocks(); vi.unstubAllGlobals(); });

it('brings a long family back at the height it had', () => {
  seenOnce(); near(outer(), true);
  expect(pixels()).toEqual(['940px', '150px']);
});
it('estimates again only the part a new helper changed, by the rows it measured', () => {
  seenOnce(); draw(14); near(outer(), true);
  expect(pixels()).toEqual(['940px', `${Math.round(3 * 940 / 12)}px`]);
});
it('keeps the heights when the list became wider or narrower: they are nearer than the estimate', () => {
  seenOnce(); width = 880; near(outer(), true);
  expect(pixels()).toEqual(['940px', '150px']);
});
it('forgets a family that was folded while it was away', () => {
  seenOnce(); act(() => toggleHelperFold('~helper:laptop/starter')); act(() => toggleHelperFold('~helper:laptop/starter')); near(outer(), true);
  for (const size of pixels()) expect(size).toContain('--explorer-row-size');
});
