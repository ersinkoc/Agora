// @vitest-environment jsdom
// t-4142: a card's holder opens the agent in one click, from the card and from its details; the board makes way for it.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { BoardEditApi } from '../net/boardEdit';
import type { BoardModel, BoardTaskModel } from '../net/view';
import { ContextMenuHost, closeContextMenu } from '../layout/ContextMenu';
import { AgentMenuContext } from './agentMenu';
import { BoardEditContext } from './boardContexts';
import { BoardColumns } from './BoardBody';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
(globalThis as { ResizeObserver?: unknown }).ResizeObserver = class { observe() {} unobserve() {} disconnect() {} };

const held = (extra: Partial<BoardTaskModel> = {}): BoardTaskModel => ({
  id: 'p/t1', taskId: 't1', title: 'Fix it', status: 'claimed', owner: 'Ada', ownerId: 'n/a', ownerState: 'working',
  context: { agentId: 'n/a', path: '/w', branch: 'main', online: true, conversation: false }, ...extra,
});
const boardOf = (task: BoardTaskModel): BoardModel => ({ projectId: 'p', project: 'Release', shared: true, folders: [], leases: [], tasks: [task] });

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => closeContextMenu()); act(() => root.unmount()); host.remove(); });

function draw(task: BoardTaskModel, open = vi.fn(), onNavigate = vi.fn(), api?: BoardEditApi) {
  act(() => root.render(
    <AgentMenuContext.Provider value={{ open }}>
      <BoardEditContext.Provider value={api}>
        <BoardColumns board={boardOf(task)} onNavigate={onNavigate} />
        <ContextMenuHost />
      </BoardEditContext.Provider>
    </AgentMenuContext.Provider>));
  return { open, onNavigate };
}
const cardOpen = () => host.querySelector<HTMLButtonElement>('[data-task-id="p/t1"] button[aria-label="Open Ada"]');
const dialog = () => document.body.querySelector<HTMLElement>('[data-board-task-dialog]');

describe("a board card's holder", () => {
  it('on a machine that is offline is not said to work (t-19180)', () => {
    const said = () => host.querySelector('[data-holder-state]')?.textContent;
    draw(held());
    expect(said()).toBe('Working');
    const tile = { id: 'n/a', name: 'Ada', kind: 'claude', accent: '', machine: 'n', workspace: '/w', state: 'working' as const, preview: '' };
    draw(held({ ownerTile: { ...tile, away: true } }));
    expect(said()).toBe('Machine away');
    draw(held({ ownerTile: tile }));
    expect(said()).toBe('Working');
  });
  it('says a narrow card the shortest word for an idle agent whose programs still work, and the sentence to a reader (t-19511)', () => {
    const tile = { id: 'n/a', name: 'Ada', kind: 'claude', accent: '', machine: 'n', workspace: '/w', state: 'idle' as const, background: true as const, preview: '' };
    draw(held({ ownerState: 'idle', ownerTile: tile }));
    const word = host.querySelector('[data-holder-state]')!;
    expect(word.getAttribute('title')).toBe('Idle · busy in the background');
    expect([...word.children].map((e) => [e.getAttribute('aria-hidden'), e.textContent])).toEqual([[null, 'Idle · busy in the background'], ['true', 'Idle · background'], ['true', 'In background']]);
  });
  it('opens from the card in one click, and the board makes way', () => {
    const { open, onNavigate } = draw(held());
    expect(cardOpen()?.getAttribute('title')).toBe(cardOpen()?.getAttribute('aria-label'));
    act(() => cardOpen()?.click());
    expect(open).toHaveBeenCalledWith('n/a');
    expect(onNavigate).toHaveBeenCalledTimes(1);
  });

  it('opens from the review column too', () => {
    draw(held({ status: 'review' }));
    expect(cardOpen()).not.toBeNull();
  });

  for (const [why, task] of [
    ['an open card', held({ status: 'open', owner: '', ownerId: undefined, context: undefined })],
    ['a holder on a machine that is offline', held({ context: { agentId: 'n/a', path: '/w', branch: '', online: false, conversation: false } })],
    ['a holder this person is not shown', held({ owner: '', ownerId: undefined, ownerHidden: true, context: undefined })],
    ['a card anchored to another agent', held({ context: { agentId: 'n/b', path: '/w', branch: '', online: true, conversation: false } })],
    ['a done card', held({ status: 'done' })],
  ] as const) it(`offers nothing for ${why}`, () => {
    draw(task);
    expect(host.querySelector('[data-task-id="p/t1"] button[aria-label^="Open "]')).toBeNull();
  });

  it('offers nothing where the window cannot open agents', () => {
    act(() => root.render(<BoardColumns board={boardOf(held())} />));
    expect(cardOpen()).toBeNull();
  });

  it("the card menu's Open its agent makes way as well", () => {
    const { open, onNavigate } = draw(held());
    act(() => { host.querySelector('[data-task-id="p/t1"]')?.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, button: 2, clientX: 9, clientY: 9 })); });
    act(() => [...document.body.querySelectorAll<HTMLElement>('[role=menu] [role^=menuitem]')].find(b => b.textContent?.includes('Open its agent'))?.click());
    expect(open).toHaveBeenCalledWith('n/a');
    expect(onNavigate).toHaveBeenCalledTimes(1);
  });

  it('is named in the details with its state, and opens from there', async () => {
    const read = vi.fn(async () => ({ detail: 'Make it pass' }));
    const { open, onNavigate } = draw(held(), vi.fn(), vi.fn(), { read } as BoardEditApi);
    await act(async () => host.querySelector<HTMLButtonElement>('button[aria-label="Details for Fix it"]')?.click());
    const holder = dialog()?.querySelector<HTMLElement>('[data-task-holder]');
    expect(holder?.textContent).toContain('Held by');
    expect(holder?.textContent).toContain('Ada');
    expect(holder?.textContent).toContain('Working');
    await act(async () => holder?.querySelector<HTMLButtonElement>('button[aria-label="Open Ada"]')?.click());
    expect(open).toHaveBeenCalledWith('n/a');
    expect(onNavigate).toHaveBeenCalledTimes(1);
    expect(dialog()).toBeNull();
  });

  it('on a machine that is offline is not said to work in the details either (t-19180)', async () => {
    const read = vi.fn(async () => ({ detail: '' }));
    const tile = { id: 'n/a', name: 'Ada', kind: 'claude', accent: '', machine: 'n', workspace: '/w', state: 'working' as const, preview: '', away: true };
    draw(held({ ownerTile: tile }), vi.fn(), vi.fn(), { read } as BoardEditApi);
    await act(async () => host.querySelector<HTMLButtonElement>('button[aria-label="Details for Fix it"]')?.click());
    const holder = dialog()?.querySelector<HTMLElement>('[data-task-holder]');
    expect(holder?.textContent).toContain('Machine away');
    expect(holder?.textContent).not.toContain('Working');
  });

  it('is named in the details without a button when it cannot be opened', async () => {
    const read = vi.fn(async () => ({ detail: '' }));
    draw(held({ owner: '', ownerId: undefined, ownerHidden: true, context: undefined }), vi.fn(), vi.fn(), { read } as BoardEditApi);
    await act(async () => host.querySelector<HTMLButtonElement>('button[aria-label="Details for Fix it"]')?.click());
    const holder = dialog()?.querySelector<HTMLElement>('[data-task-holder]');
    expect(holder?.textContent).toContain('An agent on another machine');
    expect(holder?.querySelector('button')).toBeNull();
  });

  it('is not shown in the details of an open card', async () => {
    const read = vi.fn(async () => ({ detail: '' }));
    draw(held({ status: 'open', owner: '', ownerId: undefined, context: undefined }), vi.fn(), vi.fn(), { read } as BoardEditApi);
    await act(async () => host.querySelector<HTMLButtonElement>('button[aria-label="Details for Fix it"]')?.click());
    expect(dialog()).not.toBeNull();
    expect(dialog()?.querySelector('[data-task-holder]')).toBeNull();
  });
});
