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
import { BoardColumns } from './BoardView';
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
