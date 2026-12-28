// @vitest-environment jsdom
// t-3729: the right-click menus of a board card, a file row, a Team chat message and a machine card.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import type { BoardModel, BoardTaskModel, MessageModel } from '../net/view';
import { ContextMenuHost, closeContextMenu } from '../layout/ContextMenu';
import { AgentMenuContext } from './agentMenu';
import { saveLanePrefs } from './boardColumnPrefs';
import { BoardColumns } from './BoardBody';
import { BoardEditContext } from './boardContexts';
import { BoardReviewContext } from './BoardReview';
import type { BoardEditApi } from '../net/boardEdit';
import { BoardTaskNavigation } from './boardTaskNavigation';
import { pathMenuItems } from './pathMenu';
import { TeamChat } from './TeamChat';
import { NetworkView } from './NetworkView';
import type { MachineModel } from '../net/view';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
(globalThis as { ResizeObserver?: unknown }).ResizeObserver = class { observe() {} unobserve() {} disconnect() {} };

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => closeContextMenu()); act(() => root.unmount()); host.remove(); });

const rightClick = (el: Element) => act(() => { el.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, button: 2, clientX: 9, clientY: 9 })); });
const menu = () => document.body.querySelector('[role=menu]');
const items = () => [...document.body.querySelectorAll<HTMLElement>('[role=menu] [role^=menuitem]')];
const names = () => items().map((b) => b.querySelector('.truncate')?.textContent);
const choose = (label: string) => act(() => items().find((b) => b.querySelector('.truncate')?.textContent === label)?.click());

describe('a file row', () => {
  it('opens, reveals and copies its path, in that order; a deleted one only copies', () => {
    const open = vi.fn();
    const reveal = vi.fn();
    expect(pathMenuItems('src/a.rs', { open, reveal }).map((i) => i.label)).toEqual(['Open', 'Reveal in the tree', 'Copy path']);
    expect(pathMenuItems('src/a.rs', { open, openLabel: 'files-menu-open-diff' }).map((i) => i.label)).toEqual(['Open diff', 'Copy path']);
    const only = pathMenuItems('gone.rs', {});
    expect(only.map((i) => i.label)).toEqual(['Copy path']);
    expect(only[0]?.divider).toBe(false);
  });
});

describe('a board card', () => {
  it('offers its agent, what its buttons open, and its id to copy', () => {
    const conversation = vi.fn(() => true);
    const openAgent = vi.fn();
    const task: BoardTaskModel = { id: 't1', taskId: 't-7', title: 'Fix it', status: 'claimed', owner: 'Ada',
      context: { agentId: 'n/a', online: true, conversation: true, path: 'proj', branch: '' } } as unknown as BoardTaskModel;
    const board: BoardModel = { projectId: 'p', project: 'proj', folders: [], tasks: [task], leases: [] };
    const write = vi.fn(async () => undefined);
    Object.defineProperty(navigator, 'clipboard', { value: { writeText: write }, configurable: true });
    act(() => root.render(
      <AgentMenuContext.Provider value={{ open: openAgent }}>
        <BoardTaskNavigation.Provider value={{ conversation }}>
          <BoardColumns board={board} />
          <ContextMenuHost />
        </BoardTaskNavigation.Provider>
      </AgentMenuContext.Provider>));
    rightClick(host.querySelector('[data-task-id="t1"]') as Element);
    expect(menu()?.getAttribute('aria-label')).toBe('Task: Fix it');
    expect(names()).toEqual(['Open its agent', 'Conversation', 'Copy task id']);
    choose('Open its agent');
    expect(openAgent).toHaveBeenCalledWith('n/a');
    rightClick(host.querySelector('[data-task-id="t1"]') as Element);
    choose('Conversation');
    expect(conversation).toHaveBeenCalledWith({ projectId: 'p', taskId: 't1', agentId: 'n/a' });
    rightClick(host.querySelector('[data-task-id="t1"]') as Element);
    choose('Copy task id');
    expect(write).toHaveBeenCalledWith('t-7');
  });
});

describe("a board card's Move to", () => {
  const claimed = { id: 't1', taskId: 't-7', title: 'Fix it', status: 'claimed', owner: 'Ada', ownerId: 'n/a' } as unknown as BoardTaskModel;
  const boardOf = (task: BoardTaskModel, more: Partial<BoardModel> = {}): BoardModel => ({ projectId: 'p', project: 'proj', shared: true, folders: [], tasks: [task], leases: [], ...more });
  const flush = () => act(async () => { await Promise.resolve(); await Promise.resolve(); });
  const drawEdit = (board: BoardModel, api: BoardEditApi) => act(() => root.render(
    <BoardEditContext.Provider value={api}><BoardColumns board={board} /><ContextMenuHost /></BoardEditContext.Provider>));
  const card = () => host.querySelector('[data-task-id="t1"]') as Element;
  const confirmShown = () => document.body.textContent?.includes('Take this task back from its agent and return it to Backlog?');

  it('takes a held task back through the details, asked once', async () => {
    const read = vi.fn(async () => ({ claimRevision: 3 }));
    const takeBack = vi.fn(async () => undefined);
    drawEdit(boardOf(claimed), { read, takeBack } as unknown as BoardEditApi);
    rightClick(card());
    expect(names()).toContain('Move to');
    choose('Move to');
    expect(names().filter(Boolean)).toEqual(['Backlog']);
    choose('Backlog');
    await flush();
    expect(read).toHaveBeenCalledWith('p', 't-7');
    expect(confirmShown()).toBe(true);
    expect(takeBack).not.toHaveBeenCalled();
    act(() => [...document.body.querySelectorAll('button')].find((b) => b.textContent === 'Cancel')?.click());
    expect(confirmShown()).toBe(false);
    await flush();
    expect(confirmShown()).toBe(false);
  });

  // ADR-0163 Amendment A: the owner's own Mark done and Send to review, asked in the details; the person presses the button.
  const typeIn = (el: HTMLTextAreaElement, value: string) => act(() => {
    Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')?.set?.call(el, value);
    el.dispatchEvent(new Event('input', { bubbles: true }));
  });
  const press = (name: string) => act(() => [...document.body.querySelectorAll('button')].find((b) => b.textContent === name)?.click());

  it('marks a held task done at the claim it read, with the reason, ending the claim', async () => {
    const read = vi.fn(async () => ({ claimRevision: 3 }));
    const finish = vi.fn(async () => undefined);
    drawEdit(boardOf(claimed, { shared: true, reviewEnabled: true }), { read, takeBack: vi.fn(), finish } as unknown as BoardEditApi);
    rightClick(card());
    choose('Move to');
    expect(names().filter(Boolean)).toEqual(['Backlog', 'Review', 'Done']);
    choose('Done');
    await flush();
    expect(document.body.textContent).toContain('Mark this task done yourself? Ada stops holding it');
    expect(finish).not.toHaveBeenCalled();
    typeIn(document.body.querySelector('[data-board-task-dialog] textarea') as HTMLTextAreaElement, '  fixed by hand ');
    press('Mark done');
    await flush();
    expect(finish).toHaveBeenCalledWith('p', 't-7', 'done', 3, 'fixed by hand');
  });

  // F518904: a finish that fails keeps its question open, with the reason as the person typed it and the error in it.
  it('keeps Mark done asked, with the reason typed and the error in it, when the finish fails', async () => {
    const read = vi.fn(async () => ({ claimRevision: 3 }));
    const finish = vi.fn(async () => { throw { code: 'rate.limited' }; });
    drawEdit(boardOf(claimed, { shared: true, reviewEnabled: true }), { read, takeBack: vi.fn(), finish } as unknown as BoardEditApi);
    rightClick(card());
    choose('Move to');
    choose('Done');
    await flush();
    const reason = () => document.body.querySelector('[data-board-task-dialog] textarea') as HTMLTextAreaElement | null;
    typeIn(reason() as HTMLTextAreaElement, 'fixed by hand');
    press('Mark done');
    await flush();
    expect(finish).toHaveBeenCalledTimes(1);
    expect(reason()?.value).toBe('fixed by hand');
    const asked = reason()?.closest('div.grid');
    expect(asked?.querySelector('[role=alert]')?.textContent).toBeTruthy();
    finish.mockResolvedValueOnce(undefined as never);
    press('Mark done');
    await flush();
    expect(finish).toHaveBeenLastCalledWith('p', 't-7', 'done', 3, 'fixed by hand');
  });

  it('sends an open task to review with no claim, only on a board with Review and a hub that takes it', async () => {
    const open = { ...claimed, status: 'open', owner: '', ownerId: undefined } as unknown as BoardTaskModel;
    const read = vi.fn(async () => ({ claimRevision: 0 }));
    const finish = vi.fn(async () => undefined);
    drawEdit(boardOf(open, { shared: true }), { read, edit: vi.fn(), finish } as unknown as BoardEditApi);
    rightClick(card());
    choose('Move to');
    expect(names()).not.toContain('Review');
    expect(names()).toContain('Done');
    act(() => closeContextMenu());
    drawEdit(boardOf(open, { shared: true, reviewEnabled: true }), { read, edit: vi.fn() } as unknown as BoardEditApi);
    rightClick(card());
    choose('Move to');
    expect(names()).not.toContain('Done');
    act(() => closeContextMenu());
    drawEdit(boardOf(open, { shared: true, reviewEnabled: true }), { read, edit: vi.fn(), finish } as unknown as BoardEditApi);
    rightClick(card());
    choose('Move to');
    choose('Review');
    await flush();
    expect(document.body.textContent).toContain('Send this task to Review yourself?');
    // A reason over the limit is not sent.
    const note = document.body.querySelector('[data-board-task-dialog] textarea') as HTMLTextAreaElement;
    typeIn(note, 'é'.repeat(300));
    expect([...document.body.querySelectorAll('button')].find((b) => b.textContent === 'Send to review')?.disabled).toBe(true);
    typeIn(note, '');
    press('Send to review');
    await flush();
    expect(finish).toHaveBeenCalledWith('p', 't-7', 'review', 0, '');
  });

  // t-6432: on a machine's own board, whose machine takes a person's finish (`board.finish.v1`, t-6360), sent to that machine at the
  // claim read from it (t-6381): a held task too, though that board has no Take back from the window.
  it('marks a held task done and sends an open one to review on a machine\'s own board that takes them', async () => {
    const read = vi.fn(async () => ({ claimRevision: 5 }));
    const finish = vi.fn(async () => undefined);
    const hubFinish = vi.fn(async () => undefined);
    const own = (task: BoardTaskModel, more: Partial<BoardModel> = {}) => boardOf(task, { shared: false, writer: { id: 'n1', name: 'n1' }, ...more });
    const machine = (nodeId: string) => (nodeId === 'n1' ? { read, finish } : undefined) as BoardEditApi | undefined;
    drawEdit(own(claimed, { reviewEnabled: true }), { read: vi.fn(), takeBack: vi.fn(), finish: hubFinish, machine } as unknown as BoardEditApi);
    rightClick(card());
    choose('Move to');
    expect(names().filter(Boolean)).toEqual(['Review', 'Done']);
    choose('Done');
    await flush();
    expect(read).toHaveBeenCalledWith('p', 't-7');
    expect(document.body.textContent).toContain('Mark this task done yourself? Ada stops holding it');
    // No Take back there: the hub board's own actions are not offered on a machine's board.
    expect([...document.body.querySelectorAll('button')].some((b) => b.textContent === 'Take back')).toBe(false);
    press('Mark done');
    await flush();
    expect(finish).toHaveBeenCalledWith('p', 't-7', 'done', 5, '');
    expect(hubFinish).not.toHaveBeenCalled();

    const open = { ...claimed, status: 'open', owner: '', ownerId: undefined } as unknown as BoardTaskModel;
    read.mockResolvedValue({ claimRevision: 0 });
    drawEdit(own(open, { reviewEnabled: true }), { finish: hubFinish, machine } as unknown as BoardEditApi);
    rightClick(card());
    choose('Move to');
    choose('Review');
    await flush();
    press('Send to review');
    await flush();
    expect(finish).toHaveBeenLastCalledWith('p', 't-7', 'review', 0, '');
    // A machine that does not take a finish offers neither.
    act(() => closeContextMenu());
    drawEdit(own(open, { reviewEnabled: true }), { machine: (id: string) => (id === 'n1' ? { read } : undefined) } as unknown as BoardEditApi);
    rightClick(card());
    expect(names()).not.toContain('Move to');
  });

  // t-16645: the hub holds no claim of a card that only its machine's agents keep, so a take back asked there could never be sent.
  it('offers no take back for a project on one machine, whose board the hub does not hold', () => {
    drawEdit(boardOf(claimed, { shared: undefined }), { read: vi.fn(), takeBack: vi.fn() } as unknown as BoardEditApi);
    rightClick(card());
    expect(names()).not.toContain('Move to');
  });

  it('is not offered on a frozen board, without take back, or for a done task', () => {
    // Done starts as a strip (t-16326).
    saveLanePrefs('hub:p', { 'col:done': { fold: false } });
    drawEdit(boardOf(claimed, { frozen: true }), { read: vi.fn(), takeBack: vi.fn() } as unknown as BoardEditApi);
    rightClick(card());
    expect(names()).not.toContain('Move to');
    act(() => closeContextMenu());
    drawEdit(boardOf(claimed), { read: vi.fn() } as unknown as BoardEditApi);
    rightClick(card());
    expect(names()).not.toContain('Move to');
    act(() => closeContextMenu());
    drawEdit(boardOf({ ...claimed, status: 'done' } as BoardTaskModel), { read: vi.fn(), takeBack: vi.fn(), edit: vi.fn() } as unknown as BoardEditApi);
    rightClick(card());
    expect(names()).not.toContain('Move to');
  });

  it('reads the review before Done or Backlog, and leaves the decision to its button', async () => {
    const task = { ...claimed, status: 'review', review: { state: 'pending', revision: 4, reportRevision: 4 } } as unknown as BoardTaskModel;
    const readReport = vi.fn(async () => ({ summary: 'All green.' }));
    const decide = vi.fn(async () => undefined);
    const draw = (frozen?: boolean) => act(() => root.render(
      <BoardReviewContext.Provider value={{ read: readReport, decide }}><BoardColumns board={boardOf(task, { frozen })} /><ContextMenuHost /></BoardReviewContext.Provider>));
    draw(true);
    rightClick(card());
    expect(names()).not.toContain('Move to');
    act(() => closeContextMenu());
    draw();
    rightClick(card());
    choose('Move to');
    expect(names().filter(Boolean)).toEqual(['Backlog', 'Done']);
    choose('Done');
    await flush();
    expect(readReport).toHaveBeenCalledTimes(1);
    expect(document.activeElement?.textContent).toBe('Accept');
    rightClick(card());
    choose('Move to');
    choose('Backlog');
    await flush();
    expect(readReport).toHaveBeenCalledTimes(1);
    expect(document.activeElement?.textContent).toBe('Return to Backlog');
    // A held Enter's repeats never press Accept or Return (the menu's Enter may still be down when focus lands there).
    const key = (repeat: boolean) => {
      const event = new KeyboardEvent('keydown', { key: 'Enter', repeat, bubbles: true, cancelable: true });
      act(() => { document.activeElement?.dispatchEvent(event); });
      return event.defaultPrevented;
    };
    expect(key(true)).toBe(true);
    expect(key(false)).toBe(false);
    expect(decide).not.toHaveBeenCalled();
  });
});

describe('a Team chat message', () => {
  it('shows the whole message, copies its text and shows its sender', () => {
    const open = vi.fn();
    const sender: AgentTileModel = { id: 'n/a', name: 'claude · amber', accent: 'var(--agent-teal)', machine: 'Laptop', machineId: 'laptop', workspace: 'proj', project: 'proj', state: 'working', preview: '' };
    const m = { from: 'claude · amber', fromId: 'n/a', to: 'everyone', body: 'Done with the tests.', atMs: 1000 } as unknown as MessageModel;
    const write = vi.fn(async () => undefined);
    Object.defineProperty(navigator, 'clipboard', { value: { writeText: write }, configurable: true });
    act(() => root.render(
      <AgentMenuContext.Provider value={{ open }}>
        <TeamChat messages={[m]} fleet={[sender]} now={2000} />
        <ContextMenuHost />
      </AgentMenuContext.Provider>));
    rightClick(host.querySelector('.team-msg') as Element);
    expect(menu()?.getAttribute('aria-label')).toBe('Message from claude · amber');
    expect(names().slice(0, 2)).toEqual(['Show all', 'Copy text']);
    choose('Copy text');
    expect(write).toHaveBeenCalledWith('Done with the tests.');
  });
});

describe('a machine card', () => {
  it("offers the card's own buttons, then its ⋯ menu", () => {
    const start = vi.fn();
    const m: MachineModel = { id: 'laptop', name: 'laptop', os: 'linux', online: true, agentsRunning: 0, lastSeenMs: 1000 };
    act(() => root.render(<><NetworkView now={1000} machines={[m]} agents={[]} hubName="h" onStart={start} /><ContextMenuHost /></>));
    rightClick(host.querySelector('#machine-laptop') as Element);
    expect(menu()?.getAttribute('aria-label')).toBe('More for laptop');
    expect(names()[0]).toBe('Start an agent here');
    expect(names()).toContain('Copy machine ID');
    choose('Start an agent here');
    expect(start).toHaveBeenCalledWith('laptop');
  });
});
