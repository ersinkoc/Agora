// @vitest-environment jsdom
// t-16326: a card's Conversation, Files and History are in its ⋯, for the agent that holds it now and for a recorded assignment alike;
// only what can be opened is listed.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { BoardModel, BoardTaskModel } from '../net/view';
import { BoardColumns } from './BoardBody';
import { BoardTaskNavigation } from './boardTaskNavigation';
import { anchorReadsFor, TaskAnchorAccess } from './TaskAnchor';

let host: HTMLDivElement;
let root: Root;
beforeEach(() => { vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true); setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); vi.unstubAllGlobals(); });

const board = (context: BoardTaskModel['context']): BoardModel => ({ projectId: 'p', project: 'shop', shared: true, folders: [], leases: [],
  tasks: [{ id: 'p/t-1', taskId: 't-1', title: 'Port the parser', status: 'claimed', owner: 'claude', ownerId: 'west/one', context }] });
const names = ['chat-log', 'console-files', 'console-history'].map((k) => t(k));
const openMenu = () => {
  act(() => host.querySelector<HTMLButtonElement>('[data-task-id] [aria-haspopup="menu"]')?.click());
  return [...document.querySelectorAll<HTMLElement>('[role=menuitem]')];
};
const listed = (items: HTMLElement[]) => names.filter((n) => items.some((b) => b.textContent === n));

it('lists what the holder offers now, and opens it', () => {
  const files = vi.fn(() => true);
  act(() => root.render(<BoardTaskNavigation.Provider value={{ conversation: () => true, files }}>
    <BoardColumns board={board({ agentId: 'west/one', online: true, conversation: true, branch: 'main', path: '/repo' })} /></BoardTaskNavigation.Provider>));
  const items = openMenu();
  expect(listed(items)).toEqual([names[0], names[1]]);
  act(() => items.find((b) => b.textContent === names[1])?.click());
  expect(files).toHaveBeenCalledWith({ projectId: 'p', taskId: 'p/t-1', agentId: 'west/one' });
});

const anchor = { node: 'west', machine: 'West', workspaceRef: 'w', head: 'abc', conversationId: new Uint8Array([1]) } as unknown as NonNullable<NonNullable<BoardTaskModel['context']>['anchor']>;
it('lists a recorded assignment\'s own three, and says so on the card when its place cannot be reached', () => {
  const history = vi.fn(async () => []);
  const access = { conversation: vi.fn(() => new Promise<never>(() => {})), files: () => undefined, history };
  const show = (online: boolean) => act(() => root.render(<TaskAnchorAccess.Provider value={access}>
    <BoardColumns board={board({ agentId: 'west/one', online, conversation: true, branch: 'main', path: '/repo', anchor })} /></TaskAnchorAccess.Provider>));
  show(false);
  expect(host.textContent).toContain(t('board-anchor-unavailable'));
  show(true);
  expect(host.textContent).not.toContain(t('board-anchor-unavailable'));
  const items = openMenu();
  expect(listed(items)).toEqual(names);
  act(() => items.find((b) => b.textContent === names[2])?.click());
  expect(history).toHaveBeenCalled();
});

// t-19136 M1: the hub gives History to the owner alone and Conversation to the owner and the project's members; the menu offers only that.
it('offers a recorded assignment\'s History to the owner only and its Conversation to all but a viewer', () => {
  const all = { conversation: vi.fn(() => new Promise<never>(() => {})), files: () => undefined, history: vi.fn(async () => []) };
  const listedFor = (role: 'owner' | 'member' | 'viewer') => {
    act(() => root.render(<TaskAnchorAccess.Provider value={anchorReadsFor(role, all)}>
      <BoardColumns board={board({ agentId: 'west/one', online: true, conversation: true, branch: 'main', path: '/repo', anchor })} /></TaskAnchorAccess.Provider>));
    const items = listed(openMenu());
    act(() => { document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })); });
    return items;
  };
  expect(listedFor('owner')).toEqual(names);
  expect(listedFor('member')).toEqual([names[0], names[1]]);
  expect(listedFor('viewer')).toEqual([names[1]]);
});
