// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import { CampusOverview } from './CampusOverview';
import type { campusOverview } from './overview';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => {
  setLanguage('en');
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

type Overview = ReturnType<typeof campusOverview>;
const row = (id: string) => ({ location: { machine: 'n1', floor: 'proj', agent: id }, name: id, machine: 'laptop', floor: 'proj' });
const overview = (ids: string[]): Overview => ({
  online: 1, machines: 1, working: 0, idle: 0, needsYou: ids.map(row), attentionByMachine: new Map(), tasks: { open: 0, claimed: 0, review: 0 }, work: [], connections: [],
} as unknown as Overview);
const draw = (ids: string[], model = overview(ids)) => act(() => root.render(<CampusOverview overview={model} projects={[]} changes={[]} names={new Map()}
  directory={<section className="office-machines"><button className="office-machine">Laptop</button></section>}
  locations={new Map()} now={0}
  onAnswering={() => {}} onProject={() => {}} onVisit={() => {}} onBoard={() => {}} />));

describe('the Office\'s Needs you list', () => {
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
});
