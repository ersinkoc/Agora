// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import type { BoardModel, BoardTaskModel } from '../net/view';
import { BoardColumns } from './BoardView';

// docs/ux/phone.md (t-4141): on a phone-narrow window the Board shows one column at a time behind tabs that say each column's count.
(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const task = (id: string, title: string, status: BoardTaskModel['status'] = 'open', owner = ''): BoardTaskModel => ({ id: `p/${id}`, taskId: id, title, status, owner });
const tasks = [
  task('1', 'Write the release notes'),
  task('2', 'Port the parser', 'claimed', 'codex · teal'),
  task('3', 'Tidy the docs', 'done', 'claude · amber'),
  task('4', 'Fix task 10', 'claimed', 'claude · amber'),
  task('5', 'Fix task 9'),
];
const board: BoardModel = { projectId: 'p', project: 'shop', folders: [], tasks, leases: [] };

let host: HTMLDivElement;
let root: Root;
let narrow = true;
const was = window.matchMedia;
beforeEach(() => {
  setLanguage('en');
  narrow = true;
  window.matchMedia = ((q: string) => ({ matches: narrow && q.includes('max-width: 699px'), media: q, addEventListener: () => {}, removeEventListener: () => {} })) as unknown as typeof window.matchMedia;
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  window.matchMedia = was;
});

const tabs = () => [...host.querySelectorAll<HTMLElement>('[role=tablist][aria-label="Columns"] [role=tab]')];
const chosen = () => tabs().find((tab) => tab.getAttribute('aria-selected') === 'true');
const cards = () => [...host.querySelectorAll('[data-task-id]')].map((c) => c.getAttribute('data-task-id')).sort();
const typeInto = (el: HTMLInputElement, value: string) => act(() => {
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(el, value);
  el.dispatchEvent(new Event('input', { bubbles: true }));
});

describe('the Board on a phone', () => {
  it('shows one column at a time behind tabs with counts, the first with tasks chosen', () => {
    act(() => root.render(<BoardColumns board={board} />));
    expect(tabs().map((tab) => tab.textContent)).toEqual(['Backlog 2', 'Doing 2', 'Blocked 0', 'Done 1']);
    expect(chosen()?.textContent).toBe('Backlog 2');
    expect(cards()).toEqual(['p/1', 'p/5']);
    expect(host.querySelectorAll('[data-column]')).toHaveLength(1);
    // The one column is the chosen tab's panel, named by it; the tab already says the name and count, so no heading repeats them.
    const panel = host.querySelector('[role=tabpanel]')!;
    expect(panel.getAttribute('aria-labelledby')).toBe(chosen()!.id);
    expect(chosen()!.getAttribute('aria-controls')).toBe(panel.id);
    expect(panel.querySelector('h3')).toBeNull();

    act(() => tabs()[1]!.click());
    expect(chosen()?.textContent).toBe('Doing 2');
    expect(cards()).toEqual(['p/2', 'p/4']);
  });

  it('moves between columns with the arrow keys, Home and End, one tab stop', () => {
    act(() => root.render(<BoardColumns board={board} />));
    expect(tabs().map((tab) => tab.tabIndex)).toEqual([0, -1, -1, -1]);
    act(() => { chosen()!.focus(); chosen()!.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true })); });
    expect(chosen()?.textContent).toBe('Doing 2');
    expect(document.activeElement).toBe(chosen());
    act(() => { chosen()!.dispatchEvent(new KeyboardEvent('keydown', { key: 'End', bubbles: true })); });
    expect(chosen()?.textContent).toBe('Done 1');
    expect(cards()).toEqual(['p/3']);
    act(() => { chosen()!.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true })); });
    expect(chosen()?.textContent).toBe('Backlog 2');
  });

  it('brings the chosen tab whole into view when the row scrolls, by key and by click', () => {
    const into: string[] = [];
    const was = Element.prototype.scrollIntoView;
    Element.prototype.scrollIntoView = function (this: Element, o?: boolean | ScrollIntoViewOptions) {
      into.push(`${this.textContent} ${JSON.stringify(o)}`);
    };
    try {
      act(() => root.render(<BoardColumns board={board} />));
      into.length = 0;
      act(() => { chosen()!.focus(); chosen()!.dispatchEvent(new KeyboardEvent('keydown', { key: 'End', bubbles: true })); });
      expect(into).toEqual(['Done 1 {"block":"nearest","inline":"nearest"}']);
      act(() => tabs()[1]!.click());
      expect(into.at(-1)).toBe('Doing 2 {"block":"nearest","inline":"nearest"}');
    } finally {
      Element.prototype.scrollIntoView = was;
    }
  });

  it('opens on the first column that holds a task, and keeps the chosen one while a filter empties it', () => {
    act(() => root.render(<BoardColumns board={{ ...board, tasks: tasks.filter((t) => t.status !== 'open') }} />));
    expect(chosen()?.textContent).toBe('Doing 2');
    act(() => tabs()[3]!.click());
    typeInto(host.querySelector('input[type=search]') as HTMLInputElement, 'parser');
    expect(tabs().map((tab) => tab.textContent)).toEqual(['Backlog 0', 'Doing 1', 'Blocked 0', 'Done 0']);
    expect(chosen()?.textContent).toBe('Done 0');
    expect(host.querySelector('[role=tabpanel]')?.textContent).toContain('Nothing finished yet.');
  });

  it('keeps every column side by side on a wider window, and lanes by agent are never tabs', () => {
    narrow = false;
    act(() => root.render(<BoardColumns board={board} />));
    expect(tabs()).toHaveLength(0);
    expect(host.querySelectorAll('[data-column]')).toHaveLength(4);
    act(() => root.unmount());
    narrow = true;
    root = createRoot(host);
    act(() => root.render(<BoardColumns board={board} />));
    const agent = [...host.querySelectorAll('[role=radiogroup][aria-label="Group"] [role=radio]')].find((r) => r.textContent === 'Agent') as HTMLElement;
    act(() => agent.click());
    expect(tabs()).toHaveLength(0);
    expect(host.querySelectorAll('[data-lane]')).toHaveLength(3);
  });
});
