// @vitest-environment jsdom
// t-11729 (the maintainer, 2026-12-20): a board's lanes keep a readable width, the person widens or folds one, and it is remembered on
// this device per board; an empty column starts folded to a strip with its name and count. jsdom does not lay out: this reads the rules
// and the kept choice; scripts/e2e-board-fit.mjs measures.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import type { BoardModel, BoardTaskModel } from '../net/view';
import { BoardColumns } from './BoardBody';
import { BOARDS_KEPT, clampLaneWidth, isFolded, loadLanePrefs, saveLanePrefs } from './boardColumnPrefs';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const task = (id: string, status: BoardTaskModel['status']): BoardTaskModel => ({ id: `p/${id}`, taskId: id, title: `Task ${id}`, status, owner: '' });
const board = (projectId = 'p'): BoardModel => ({
  projectId, project: 'shop', folders: [], leases: [], reviewEnabled: false,
  tasks: [task('1', 'open'), task('2', 'claimed'), task('4', 'done')],
});

let host: HTMLDivElement;
let root: Root;
beforeEach(() => {
  localStorage.clear();
  setLanguage('en');
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  localStorage.clear();
});

const lane = (column: string) => host.querySelector<HTMLElement>(`[data-column=${column}]`)!;
const key = (el: Element, k: string) => act(() => { el.dispatchEvent(new KeyboardEvent('keydown', { key: k, bubbles: true })); });

describe('a board lane\'s fold and width (t-11729)', () => {
  it('folds an empty column to a strip with its name and count, which unfolds it, and remembers that', () => {
    act(() => root.render(<BoardColumns board={board()} />));
    const strip = lane('blocked').querySelector<HTMLButtonElement>('[data-lane-unfold]')!;
    expect(lane('blocked').hasAttribute('data-folded')).toBe(true);
    // Its name is what it shows (axe: label-content-name-mismatch); the tooltip says what a press does.
    expect(strip.hasAttribute('aria-label')).toBe(false);
    expect(strip.textContent).toBe('Blocked 0');
    expect(strip.getAttribute('title')).toBe('Show Blocked, 0 tasks');
    expect(strip.getAttribute('aria-expanded')).toBe('false');
    act(() => strip.click());
    expect(lane('blocked').hasAttribute('data-folded')).toBe(false);
    expect(lane('blocked').querySelector('h3')?.textContent).toContain('Blocked');
    expect(loadLanePrefs('hub:p')).toEqual({ 'col:blocked': { fold: false } });
  });

  it('folds a column with tasks from its head, keeps it folded on the next visit, and only on that board', () => {
    act(() => root.render(<BoardColumns board={board()} />));
    const fold = lane('backlog').querySelector<HTMLButtonElement>('[data-lane-fold]')!;
    expect(fold.getAttribute('aria-label')).toBe('Fold Backlog');
    act(() => fold.click());
    expect(lane('backlog').hasAttribute('data-folded')).toBe(true);
    expect(lane('backlog').querySelector('[data-lane-unfold]')?.getAttribute('title')).toBe('Show Backlog, 1 task');
    act(() => root.unmount());
    root = createRoot(host);
    act(() => root.render(<BoardColumns board={board()} />));
    expect(lane('backlog').hasAttribute('data-folded')).toBe(true);
    act(() => root.render(<BoardColumns board={board('other')} />));
    expect(lane('backlog').hasAttribute('data-folded')).toBe(false);
  });

  it('never folds a column only because the filter hides its cards', () => {
    act(() => root.render(<BoardColumns board={board()} />));
    act(() => {
      const input = host.querySelector<HTMLInputElement>('[data-board-tools] input')!;
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(input, 'Task 1');
      input.dispatchEvent(new Event('input', { bubbles: true }));
    });
    expect(lane('done').querySelector('[data-task-id]')).toBeNull();
    expect(lane('done').hasAttribute('data-folded')).toBe(false);
    expect(lane('blocked').hasAttribute('data-folded')).toBe(true);
  });

  it('starts Done as a strip that opens for a filter, and a choice kept from before wins over that start (t-16326)', () => {
    act(() => root.render(<BoardColumns board={board()} />));
    expect(lane('done').hasAttribute('data-folded')).toBe(true);
    expect(lane('done').querySelector('button')?.title).toContain('Done');
    act(() => root.unmount());
    saveLanePrefs('hub:p', { 'col:done': { fold: false } });
    root = createRoot(host);
    act(() => root.render(<BoardColumns board={board()} />));
    expect(lane('done').hasAttribute('data-folded')).toBe(false);
  });

  it('a folded column still takes a dropped card: it keeps its column', () => {
    act(() => root.render(<BoardColumns board={board()} />));
    expect(lane('blocked').getAttribute('data-column')).toBe('blocked');
  });

  it('widens and narrows a lane from its edge with the keyboard, kept within its least and most, Enter back to the usual', () => {
    act(() => root.render(<BoardColumns board={board()} />));
    const edge = lane('doing').querySelector<HTMLElement>('[data-lane-edge]')!;
    expect(edge.getAttribute('role')).toBe('separator');
    expect(edge.getAttribute('aria-label')).toBe('Width of Doing');
    expect(edge.tabIndex).toBe(0);
    key(edge, 'End');
    expect(lane('doing').style.flex).toBe('0 0 640px');
    expect(loadLanePrefs('hub:p')['col:doing']).toEqual({ width: 640 });
    key(edge, 'ArrowRight');
    expect(lane('doing').style.flex).toBe('0 0 640px');
    key(edge, 'ArrowLeft');
    expect(lane('doing').style.flex).toBe('0 0 608px');
    key(edge, 'Home');
    expect(lane('doing').style.flex).toBe('0 0 240px');
    key(edge, 'Enter');
    expect(lane('doing').style.flex).toBe('1 0 15rem');
    expect(loadLanePrefs('hub:p')['col:doing']).toBeUndefined();
  });

  it('keeps a lane\'s width when it is folded and unfolded', () => {
    act(() => root.render(<BoardColumns board={board()} />));
    act(() => lane('done').querySelector<HTMLButtonElement>('[data-lane-unfold]')!.click());
    key(lane('done').querySelector('[data-lane-edge]')!, 'End');
    act(() => lane('done').querySelector<HTMLButtonElement>('[data-lane-fold]')!.click());
    act(() => lane('done').querySelector<HTMLButtonElement>('[data-lane-unfold]')!.click());
    expect(lane('done').style.flex).toBe('0 0 640px');
  });
});

describe('the kept choices', () => {
  it('reads anything malformed as no choice', () => {
    localStorage.setItem('agora.board.lanes.v1', '{"order":["a"],"boards":{"a":{"x":{"fold":"yes","width":-3},"y":{"width":300.4}}}}');
    expect(loadLanePrefs('a')).toEqual({ y: { width: 300 } });
    localStorage.setItem('agora.board.lanes.v1', 'not json');
    expect(loadLanePrefs('a')).toEqual({});
  });

  it('keeps the boards used last, at most a fixed number', () => {
    for (let i = 0; i <= BOARDS_KEPT; i++) saveLanePrefs(`b${i}`, { x: { fold: true } });
    expect(loadLanePrefs('b0')).toEqual({});
    expect(loadLanePrefs(`b${BOARDS_KEPT}`)).toEqual({ x: { fold: true } });
  });

  it('folds only an empty column on its own, and the person\'s choice wins', () => {
    expect(isFolded(undefined, true)).toBe(true);
    expect(isFolded(undefined, false)).toBe(false);
    expect(isFolded({ fold: false }, true)).toBe(false);
    expect(isFolded({ fold: true }, false)).toBe(true);
    expect(clampLaneWidth(10, 16)).toBe(240);
    expect(clampLaneWidth(9999, 16)).toBe(640);
  });
});
