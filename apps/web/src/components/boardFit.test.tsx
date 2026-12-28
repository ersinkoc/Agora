// @vitest-environment jsdom
// t-4304 (UI round 3, R3-11, mac/agent-67's finding on t-4270): the Board chose its four columns from the window's width (xl:grid-cols-4),
// so at 1280 px with the right sidebar open each column was 134 px and a card's Working chip ran past its card, the Backlog count cut.
// The columns follow the board's own width: since ADR-0163 one row of columns, each 15rem (t-11729, t-16326; a holder is named whole, t-4499),
// that scrolls sideways when they do not fit. jsdom does not lay out, so this reads the rules; scripts/e2e-board-fit.mjs measures.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import type { BoardModel, BoardTaskModel } from '../net/view';
import { BoardColumns } from './BoardBody';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const task = (id: string, status: BoardTaskModel['status']): BoardTaskModel => ({ id: `p/${id}`, taskId: id, title: `Task ${id}`, status, owner: '' });
const board = (reviewEnabled: boolean): BoardModel => ({
  projectId: 'p', project: 'shop', folders: [], leases: [], reviewEnabled,
  tasks: [task('1', 'open'), task('2', 'claimed'), ...(reviewEnabled ? [task('3', 'review')] : []), task('4', 'done')],
});

let host: HTMLDivElement;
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

const classes = (el: Element | null | undefined) => (el?.getAttribute('class') ?? '').split(/\s+/);

describe('the Board\'s columns fit the board, not the window (R3-11)', () => {
  // ADR-0163: one row of columns, each 15rem and sharing the rest, that scrolls sideways when they do not all fit; nothing is
  // chosen from the window's width.
  it('lays every column in one row of 15rem that scrolls sideways', () => {
    act(() => root.render(<BoardColumns board={board(true)} />));
    const lanes = host.querySelector('[data-board-lanes]');
    expect(lanes?.querySelectorAll('section')).toHaveLength(5);
    expect(classes(lanes?.parentElement)).toContain('@container');
    const c = classes(lanes);
    expect(c).toEqual(expect.arrayContaining(['flex', 'overflow-x-auto', 'overflow-y-hidden']));
    expect(c.filter((x) => /^(sm|md|lg|xl|2xl):/.test(x))).toEqual([]);
    expect(c).toContain('board-lane-row');
    // t-11729: each column is 15rem and may grow to share the rest; Blocked and Done start as slim strips (t-16326).
    for (const lane of lanes?.querySelectorAll<HTMLElement>('section:not([data-folded])') ?? []) {
      expect(classes(lane)).toContain('min-w-[var(--board-column-min)]');
      expect(lane.style.flex).toBe('1 0 15rem');
    }
    expect([...lanes?.querySelectorAll('section[data-folded]') ?? []].map((lane) => lane.getAttribute('data-column'))).toEqual(['blocked', 'done']);
  });

  it('does so without Review too: Backlog, Doing, Blocked and Done', () => {
    act(() => root.render(<BoardColumns board={board(false)} />));
    const lanes = host.querySelector('[data-board-lanes]');
    expect([...lanes?.querySelectorAll('section') ?? []].map((lane) => lane.getAttribute('data-column'))).toEqual(['backlog', 'doing', 'blocked', 'done']);
    expect(classes(lanes)).toContain('overflow-x-auto');
  });
});
