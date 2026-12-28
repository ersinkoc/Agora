// @vitest-environment jsdom
// t-5499 keeps each column independently scrollable. On short phones the project controls can scroll away (t-13301).
// The browser checks in e2e-board-scroll.mjs and e2e-window-fit.mjs measure the actual frames.
import { readFileSync } from 'node:fs';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import type { BoardModel, BoardTaskModel } from '../net/view';
import { COLUMN_PAGE } from './boardColumns';
import { BoardColumns } from './BoardBody';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const task = (id: string, status: BoardTaskModel['status'], owner = ''): BoardTaskModel => ({ id: `p/${id}`, taskId: id, title: `Task ${id}`, status, owner });
const many = (n: number, status: BoardTaskModel['status'], from = 0) => Array.from({ length: n }, (_, i) => task(`${status}-${from + i}`, status, status === 'open' ? '' : 'Ada'));
const board = (tasks: BoardTaskModel[], reviewEnabled = false): BoardModel => ({ projectId: 'p', project: 'shop', folders: [], leases: [], reviewEnabled, tasks });

// A board laid out this wide: the frame's ResizeObserver hears it (jsdom has none of its own).
let width = 0;
const watchers = new Set<ResizeObserverCallback>();
class FakeResizeObserver {
  constructor(private cb: ResizeObserverCallback) { watchers.add(cb); }
  observe() {}
  unobserve() {}
  disconnect() { watchers.delete(this.cb); }
}
const layOut = (px: number) => act(() => {
  width = px;
  for (const cb of watchers) cb([{ contentRect: { width: px } } as ResizeObserverEntry], {} as ResizeObserver);
});

let host: HTMLDivElement;
let root: Root;
const was = { ro: globalThis.ResizeObserver, rect: HTMLElement.prototype.getBoundingClientRect };
beforeEach(() => {
  setLanguage('en');
  document.documentElement.style.setProperty('--board-column-min', '280px');
  width = 1100;
  globalThis.ResizeObserver = FakeResizeObserver as unknown as typeof ResizeObserver;
  HTMLElement.prototype.getBoundingClientRect = function () { return { width, height: 600, top: 0, left: 0, right: width, bottom: 600, x: 0, y: 0, toJSON() {} } as DOMRect; };
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  document.documentElement.style.removeProperty('--board-column-min');
  watchers.clear();
  globalThis.ResizeObserver = was.ro;
  HTMLElement.prototype.getBoundingClientRect = was.rect;
});

const classes = (el: Element | null | undefined) => (el?.getAttribute('class') ?? '').split(/\s+/);
const tabs = () => [...host.querySelectorAll('[role=tablist] [role=tab]')].map(tab => tab.textContent);

describe('the Board scrolls each column independently (t-5499)', () => {
  it('fills the board with lanes that never scroll it, each lane scrolling its own cards under its head', () => {
    act(() => root.render(<BoardColumns board={board([...many(3, 'open'), ...many(2, 'claimed'), ...many(1, 'done')])} />));
    const lanes = host.querySelector('[data-board-lanes]');
    // ADR-0163: one row of columns, as tall as the board, that scrolls sideways only.
    expect(classes(lanes)).toEqual(expect.arrayContaining(['overflow-x-auto', 'overflow-y-hidden', 'min-h-0', 'flex-1']));
    expect(classes(lanes).filter(c => /^overflow-(y-)?auto$/.test(c))).toEqual([]);
    const sections = [...host.querySelectorAll('[data-column]')];
    expect(sections.map(s => s.getAttribute('data-column'))).toEqual(['backlog', 'doing', 'blocked', 'done']);
    // t-11729: the empty Blocked column is folded to a strip that unfolds it.
    expect(sections.filter(s => s.hasAttribute('data-folded')).map(s => s.getAttribute('data-column'))).toEqual(['blocked']);
    for (const section of sections.filter(s => !s.hasAttribute('data-folded'))) {
      expect(classes(section)).toEqual(expect.arrayContaining(['flex', 'flex-col', 'min-h-0']));
      // The head stays (it is outside the scroll and does not shrink); the cards are inside it.
      const head = section.querySelector(':scope > h3');
      expect(classes(head)).toContain('flex-none');
      const scroll = section.querySelector(':scope > [data-lane-scroll]');
      expect(classes(scroll)).toEqual(expect.arrayContaining(['overflow-y-auto', 'min-h-0', 'flex-1', 'overscroll-y-contain']));
      if (section.getAttribute('data-column') !== 'blocked') expect(scroll?.querySelector('ul [data-task-id]')).not.toBeNull();
    }
  });

  it('pages a long column 50 at a time, Show more at the end of its own scroll', () => {
    expect(COLUMN_PAGE).toBe(50);
    act(() => root.render(<BoardColumns board={board([...many(120, 'open'), ...many(1, 'done')])} />));
    const backlog = host.querySelector('[data-column=backlog]')!;
    const scroll = backlog.querySelector('[data-lane-scroll]')!;
    expect(scroll.querySelectorAll('[data-task-id]')).toHaveLength(50);
    const more = scroll.lastElementChild as HTMLButtonElement;
    expect(more.tagName).toBe('BUTTON');
    expect(more.textContent).toBe('Show more (50 of 120)');
    act(() => more.click());
    expect(scroll.querySelectorAll('[data-task-id]')).toHaveLength(100);
    expect(scroll.lastElementChild?.textContent).toBe('Show more (100 of 120)');
    act(() => (scroll.lastElementChild as HTMLButtonElement).click());
    expect(scroll.querySelectorAll('[data-task-id]')).toHaveLength(120);
    expect(scroll.querySelector('button.kit-btn--ghost')).toBeNull();
  });

  it('shows the columns as tabs where one does not fit, from the board\'s own width', () => {
    // t-11729: one 20rem column and the row's padding (1.5rem at 16 px) fit at exactly 344 px; wider, the columns scroll sideways.
    act(() => root.render(<BoardColumns board={board([...many(2, 'open'), ...many(1, 'claimed'), ...many(1, 'done')])} />));
    layOut(720);
    expect(tabs()).toEqual([]);
    expect(host.querySelectorAll('[data-column]')).toHaveLength(4);
    layOut(400);
    expect(tabs()).toEqual([]);
    layOut(343);
    expect(tabs()).toEqual(['Backlog 2', 'Doing 1', 'Blocked 0', 'Done 1']);
    expect(host.querySelectorAll('[data-column]')).toHaveLength(1);
    // The one column fills the board and scrolls by itself, as each column does side by side.
    const panel = host.querySelector('[role=tabpanel]');
    expect(classes(panel)).not.toContain('min-w-[var(--board-column-min)]');
    expect(classes(panel?.querySelector(':scope > [data-lane-scroll]'))).toContain('overflow-y-auto');
    expect(classes(host.querySelector('[data-board-lanes]'))).not.toContain('overflow-x-auto');
    layOut(344);
    expect(tabs()).toEqual([]);
  });

  it('with Review, the same rule: tabs only where one column does not fit', () => {
    act(() => root.render(<BoardColumns board={board([...many(1, 'open'), ...many(1, 'claimed'), ...many(1, 'review'), ...many(1, 'done')], true)} />));
    layOut(344);
    expect(tabs()).toEqual([]);
    expect(host.querySelectorAll('[data-column]')).toHaveLength(5);
    layOut(343);
    expect(tabs()).toEqual(['Backlog 1', 'Doing 1', 'Review 1', 'Blocked 0', 'Done 1']);
  });

  it('keeps every column side by side until the board is laid out', () => {
    width = 0;
    act(() => root.render(<BoardColumns board={board([...many(1, 'open'), ...many(1, 'done')])} />));
    expect(tabs()).toEqual([]);
  });

  it('puts agents\' lanes in one row that scrolls sideways, each lane as tall as the board', () => {
    act(() => root.render(<BoardColumns board={board([...many(2, 'claimed'), task('x', 'open')])} />));
    act(() => (host.querySelector('[role=radiogroup][aria-label=Group] [title=Agent]') as HTMLButtonElement).click());
    const lanes = host.querySelector('[data-board-lanes]');
    expect(classes(lanes)).toEqual(expect.arrayContaining(['flex', 'overflow-x-auto', 'overflow-y-hidden', 'min-h-0', 'flex-1']));
    const sections = [...host.querySelectorAll('[data-lane]')];
    expect(sections.length).toBeGreaterThan(1);
    for (const section of sections) {
      expect(classes(section)).toContain('min-w-[var(--board-column-min)]');
      expect((section as HTMLElement).style.flex).toBe('1 0 20rem');
      expect(classes(section.querySelector(':scope > [data-lane-scroll]'))).toContain('overflow-y-auto');
    }
  });

  it('keeps the desktop frame fixed and lets short phones scroll the controls above the lanes', () => {
    const shell = readFileSync('src/shell/shell.css', 'utf8');
    const rule = (css: string, sel: string) => css.match(new RegExp(`^\\${sel} \\{([^}]*)\\}`, 'm'))?.[1] ?? '';
    // The main area's scroll (flex: 1; min-height: 0) becomes a frame that does not scroll where it holds the Board's columns.
    expect(rule(shell, '.shell-scroll')).toMatch(/min-height: 0/);
    const frame = shell.match(/^\.shell-scroll:has\(> \[data-board-frame\]\) \{([^}]*)\}/m)?.[1] ?? '';
    expect(frame).toMatch(/display: flex/);
    expect(frame).toMatch(/flex-direction: column/);
    expect(frame).toMatch(/overflow: hidden/);
    const places = readFileSync('src/shell/BoardPlace.tsx', 'utf8');
    // The project's head, tabs and columns are the scroll area's direct children, so the columns fill its height.
    expect(places).toMatch(/<div className="shell-scroll">\s*<MainHead title=\{board\.project\}/);
    expect(places).toMatch(/<DetailTabs[^]*?<BoardTasks board=\{board\}/);
    // The columns are the last of a fragment with nothing around it, in the part of the projects' own pages (t-15604).
    expect(readFileSync('src/shell/boardProject.tsx', 'utf8')).toMatch(/export function BoardTasks\([^]*?return <>[^]*?<BoardColumns board=\{board\}[^\n]*\n {2}<\/>;/);
    const phone = readFileSync('src/phone/phone.css', 'utf8');
    expect(rule(phone, '.phone-board')).toMatch(/flex: 1/);
    expect(rule(phone, '.phone-board')).toMatch(/overflow: hidden/);
    expect(phone).toContain('.phone-board:has(> [data-board-frame]) { overflow-y: auto; }');
    expect(phone).toMatch(/\.phone-board > \[data-board-frame\] \{ flex: 1 0 auto; \}/);
    expect(phone).toMatch(/\.phone-board :is\(\[data-board-lanes\][^}]*min-height: [^}]*var\(--tap\)/);
  });
});
