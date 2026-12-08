// @vitest-environment jsdom
// t-4304 (UI round 3, R3-11, mac/agent-67's finding on t-4270): the Board chose its four columns from the window's width (xl:grid-cols-4),
// so at 1280 px with the right sidebar open each column was 134 px and a card's Working chip ran past its card, the Backlog count cut.
// The columns are chosen from the board's own width (a container query on the board): four at 54rem (864 px) and more, two at 28rem and
// more, one below; three columns (no Review) at 41rem. t-4499 (R7-1) raised them from 44, 26 and 36rem: a column is at least ~200 px,
// so a holder is named whole. jsdom does not lay out, so this reads the rules; scripts/e2e-board-fit.mjs measures.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import type { BoardModel, BoardTaskModel } from '../net/view';
import { BoardColumns } from './BoardView';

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
  it('chooses four columns from the board\'s own width', () => {
    act(() => root.render(<BoardColumns board={board(true)} />));
    const lanes = host.querySelector('[data-board-lanes]');
    expect(lanes?.querySelectorAll('section')).toHaveLength(4);
    expect(classes(lanes?.parentElement)).toContain('@container');
    const c = classes(lanes);
    expect(c).toContain('@min-[28rem]:grid-cols-2');
    expect(c).toContain('@min-[54rem]:grid-cols-4');
    expect(c.filter((x) => /^(sm|md|lg|xl|2xl):/.test(x))).toEqual([]);
  });

  it('chooses three columns (no Review) from the board\'s own width too', () => {
    act(() => root.render(<BoardColumns board={board(false)} />));
    const lanes = host.querySelector('[data-board-lanes]');
    expect(lanes?.querySelectorAll('section')).toHaveLength(3);
    const c = classes(lanes);
    expect(c).toContain('@min-[41rem]:grid-cols-3');
    expect(c.filter((x) => /^(sm|md|lg|xl|2xl):/.test(x))).toEqual([]);
  });
});
