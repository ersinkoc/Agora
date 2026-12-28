// @vitest-environment jsdom
// t-4477 (R6-3), t-16326: who holds a card is named in two lines: the name, which keeps the room, then its state's word and its machine.
// The widths themselves are measured in a browser by scripts/e2e-board-fit.mjs (check 3).
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { BoardModel, BoardTaskModel } from '../net/view';
import { BoardColumns } from './BoardBody';
import { AgentMenuContext } from './agentMenu';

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
    expect(chip()?.querySelector('b[title]')?.getAttribute('title')).toBe('claude · amber');
  });

  it('says the state in a word under the name, frames the card that needs the person, and Review opens its agent (t-16326)', () => {
    const open = vi.fn();
    const held = task({ context: { agentId: 'n/a', path: '/w', branch: '', online: true, conversation: true } });
    act(() => root.render(<AgentMenuContext.Provider value={{ open } as never}><BoardColumns board={boardOf(held)} /></AgentMenuContext.Provider>));
    expect(chip()?.querySelector('.kit-word')?.textContent).toBe(t('state-needs-you'));
    expect(host.querySelector('[data-task-id="p/t1"]')?.classList.contains('board-card--needs')).toBe(true);
    act(() => chip()?.querySelector<HTMLButtonElement>('[data-board-answer]')?.click());
    expect(open).toHaveBeenCalledWith('n/a');
    act(() => root.render(<BoardColumns board={boardOf(task({ ownerState: 'working' }))} />));
    expect(host.querySelector('.board-card--needs, [data-board-answer]')).toBeNull();
  });

  it('draws no state for a task that is not being worked on', () => {
    act(() => root.render(<BoardColumns board={boardOf(task({ status: 'review' }))} />));
    expect(chip()?.querySelector('.kit-word')).toBeNull();
  });
});
