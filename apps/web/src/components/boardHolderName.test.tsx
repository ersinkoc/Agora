// @vitest-environment jsdom
// t-4477 (R6-3): a board card's holder chip names its agent at every column width. The chip carries the state twice, as a pill and as a
// mark; app.css (`.board-chips`, a size container) shows the pill on a wide card and the mark on a narrow one, so the name keeps the room.
// The widths themselves are measured in a browser by scripts/e2e-board-fit.mjs (check 3); here: the parts are there and say the same.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { BoardModel, BoardTaskModel } from '../net/view';
import { BoardColumns } from './BoardView';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
(globalThis as { ResizeObserver?: unknown }).ResizeObserver = class { observe() {} unobserve() {} disconnect() {} };

const task = (extra: Partial<BoardTaskModel> = {}): BoardTaskModel => ({
  id: 'p/t1', taskId: 't1', title: 'Keep the session cookie', status: 'claimed', owner: 'claude · amber', ownerId: 'n/a', ownerState: 'needs-you',
  ownerAvatar: { kind: 'claude', accent: 'var(--agent-amber)' }, ...extra,
});
const boardOf = (x: BoardTaskModel): BoardModel => ({ projectId: 'p', project: 'login-fix', shared: true, folders: [], leases: [], tasks: [x] });

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const chip = () => host.querySelector<HTMLElement>('[data-task-id="p/t1"] [data-board-holder]');

describe("a board card's holder chip (t-4477)", () => {
  it('sits in the measured chips row and names the agent, with its whole name as the tooltip', () => {
    act(() => root.render(<BoardColumns board={boardOf(task())} />));
    expect(chip()?.closest('.board-chips')).not.toBeNull();
    expect(chip()?.querySelector('span[title]')?.getAttribute('title')).toBe('claude · amber');
  });

  it('carries the state as a pill and as a mark that says the same word', () => {
    act(() => root.render(<BoardColumns board={boardOf(task())} />));
    const word = t('state-needs-you');
    expect(chip()?.querySelector('.board-holder__pill')?.textContent).toContain(word);
    const mark = chip()?.querySelector('.board-holder__mark .kit-mark');
    expect(mark?.getAttribute('title')).toBe(word);
    expect(mark?.querySelector('.sr-only')?.textContent).toBe(word);
  });

  it('draws no state for a task that is not being worked on', () => {
    act(() => root.render(<BoardColumns board={boardOf(task({ status: 'review' }))} />));
    expect(chip()?.querySelector('.board-holder__pill, .board-holder__mark')).toBeNull();
  });
});
