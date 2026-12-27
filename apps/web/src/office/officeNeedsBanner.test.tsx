// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import { needsPanel } from '../net/needsPanel';
import { CampusOverview } from './CampusOverview';
import type { campusOverview } from './overview';

// t-3145: while the Office's "Needs you" list is on screen, the window's "N things need you" banner is a copy of what it draws (each
// row's agent and the requests drawn for it), so the list tells the window which items those are. Rows past "Show more" are not drawn,
// and a list scrolled off screen does not count.

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

// jsdom has no IntersectionObserver: this one lets a test say whether the list is on screen.
const observers = new Set<FakeObserver>();
class FakeObserver {
  targets: Element[] = [];
  constructor(private callback: IntersectionObserverCallback) { observers.add(this); }
  observe(target: Element) { this.targets.push(target); }
  unobserve() { /* not used */ }
  disconnect() { observers.delete(this); }
  takeRecords() { return []; }
}
const onScreen = (isIntersecting: boolean) => act(() => {
  for (const o of observers) (o as unknown as { callback: IntersectionObserverCallback }).callback(
    o.targets.map((target) => ({ target, isIntersecting } as IntersectionObserverEntry)), o as unknown as IntersectionObserver);
});

let host: HTMLElement;
let root: Root;
beforeEach(() => {
  setLanguage('en');
  (globalThis as { IntersectionObserver?: unknown }).IntersectionObserver = FakeObserver;
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  observers.clear();
  delete (globalThis as { IntersectionObserver?: unknown }).IntersectionObserver;
});

type Overview = ReturnType<typeof campusOverview>;
const row = (id: string) => ({ location: { machine: 'n1', floor: 'proj', agent: id }, name: id, machine: 'laptop', floor: 'proj' });
const overview = (ids: string[]): Overview => ({
  online: 1, machines: 1, working: 0, idle: 0, needsYou: ids.map(row), attentionByMachine: new Map(), tasks: { open: 0, claimed: 0, review: 0 }, work: [], connections: [],
} as unknown as Overview);
const requests = new Map([['n1/a1', ['n1/r1', 'n1/r2']], ['n1/a5', ['n1/r5']]]);
const draw = (ids: string[], model = overview(ids)) => act(() => root.render(<CampusOverview overview={model} projects={[]} changes={[]} names={new Map()}
  directory={<section className="office-machines"><button className="office-machine">Laptop</button></section>}
  locations={new Map()} now={0} ask={(id) => requests.has(id) ? <p>ask</p> : undefined} requestIds={(id) => requests.get(id) ?? []}
  onAnswering={() => {}} onProject={() => {}} onVisit={() => {}} onBoard={() => {}} />));

describe('the Office\'s Needs you list and the window\'s banner', () => {
  it.each(['en', 'tr'] as const)('shows the queue total and jumps to a machine without opening it in %s', (lang) => {
    setLanguage(lang);
    draw(['a', 'b', 'c', 'd', 'e', 'f']);
    expect(host.querySelector('.office-queue-title h3')?.textContent).toContain('6');
    expect(host.querySelector('.office-campus-more')?.textContent).toContain('2');
    act(() => host.querySelector<HTMLButtonElement>('.office-jump')!.click());
    expect(document.activeElement).toBe(host.querySelector('.office-machine'));
  });

  it('keeps the third project floor distinct from the hidden rows of the queue', () => {
    const model = overview([]);
    model.tasks.open = 1;
    const floors = ['a', 'b', 'c'].map((machine) => ({
      machine, machineName: machine, floor: 'project', floorName: 'Project', agents: 1, online: true,
    }));
    model.work = [{ id: 'proj', name: 'Project', count: 1, review: 0, floors }];
    draw([], model);
    expect(host.querySelectorAll('button.office-project-floor')).toHaveLength(2);
    const more = host.querySelector('.office-project-more');
    expect(more?.textContent).toBe('+1');
    expect(more?.getAttribute('title')).toBe('Show more');
  });

  it('counts only while on screen: the drawn rows\' agents and their requests', () => {
    draw(['n1/a1', 'n1/a2']);
    expect(needsPanel.covers('n1/a1')).toBe(false); // not seen yet
    onScreen(true);
    expect(['n1/a1', 'n1/r1', 'n1/r2', 'n1/a2'].map((key) => needsPanel.covers(key))).toEqual([true, true, true, true]);
    expect(needsPanel.covers('n1/a3')).toBe(false); // not in the list (another project's, or offline)
    expect(needsPanel.covers('pair:p1')).toBe(false); // a machine asking to join is not in the Office
    onScreen(false);
    expect(needsPanel.covers('n1/a1')).toBe(false);
  });

  it('does not count the rows past "Show more" until they are drawn', () => {
    draw(['n1/a1', 'n1/a2', 'n1/a3', 'n1/a4', 'n1/a5']);
    onScreen(true);
    expect(needsPanel.covers('n1/a4')).toBe(true);
    expect(needsPanel.covers('n1/a5')).toBe(false);
    expect(needsPanel.covers('n1/r5')).toBe(false);
    const more = [...host.querySelectorAll('button')].find((b) => b.textContent === 'Show 1 more');
    act(() => more!.click());
    expect(needsPanel.covers('n1/a5')).toBe(true);
    expect(needsPanel.covers('n1/r5')).toBe(true);
  });

  it('stops counting when the list goes (the last row answered, or the Office closed)', () => {
    draw(['n1/a1']);
    onScreen(true);
    expect(needsPanel.covers('n1/r1')).toBe(true);
    draw([]);
    expect(needsPanel.covers('n1/r1')).toBe(false);
    draw(['n1/a1']);
    onScreen(true);
    act(() => root.render(<></>));
    expect(needsPanel.covers('n1/a1')).toBe(false);
    expect(needsPanel.isShown()).toBe(false);
  });
});
