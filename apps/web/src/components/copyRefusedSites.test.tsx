// @vitest-environment jsdom
// t-6417: every copy that used to drop a refusal now says it in the window's notice (net/copyRefused.ts, t-6414), with the text to
// copy by hand: a board card's Copy task id, a Team chat message's Copy text, a machine card's Copy machine ID, a file row's Copy path,
// the edit menus' Copy and Copy link, and the trust command's Copy (which says Copied only when it copied).
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import type { BoardModel, BoardTaskModel, MachineModel, MessageModel } from '../net/view';
import { ContextMenuHost, closeContextMenu } from '../layout/ContextMenu';
import { copyItem, linkItems } from '../layout/editMenus';
import { copyRefused } from '../net/copyRefused';
import { AgentMenuContext } from './agentMenu';
import { BoardColumns } from './BoardView';
import { NetworkView } from './NetworkView';
import { pathMenuItems } from './pathMenu';
import { TeamChat } from './TeamChat';
import { TrustCommand } from './TrustHint';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
(globalThis as { ResizeObserver?: unknown }).ResizeObserver = class { observe() {} unobserve() {} disconnect() {} };

let host: HTMLElement;
let root: Root;
let written: string[];
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); written = []; });
afterEach(() => {
  act(() => closeContextMenu()); act(() => root.unmount()); host.remove();
  act(() => copyRefused.close());
  Reflect.deleteProperty(navigator, 'clipboard');
  Reflect.deleteProperty(document, 'execCommand');
});

// The browser: the clipboard API writes, or refuses; the copy command it falls back to (net/clipboard.ts) refuses as well.
const browser = (refuses: boolean) => {
  Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText: async (text: string) => { if (refuses) throw new DOMException('', 'NotAllowedError'); written.push(text); } } });
  Object.defineProperty(document, 'execCommand', { configurable: true, value: () => false });
};
const settle = async () => { for (let i = 0; i < 5; i++) await act(async () => { await Promise.resolve(); }); };
const rightClick = (el: Element) => act(() => { el.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, button: 2, clientX: 9, clientY: 9 })); });
const choose = async (label: string) => {
  const item = [...document.body.querySelectorAll<HTMLElement>('[role=menu] [role^=menuitem]')].find((b) => b.querySelector('.truncate')?.textContent === label);
  expect(item, label).toBeDefined();
  act(() => { item?.click(); });
  await settle();
};
const runItem = async (items: { label: string; run?: () => void }[], label: string) => {
  const item = items.find((i) => i.label === label);
  expect(item, label).toBeDefined();
  act(() => { item?.run?.(); });
  await settle();
};

describe('a refused copy is said in the notice', () => {
  it("a board card's Copy task id", async () => {
    browser(true);
    const task = { id: 't1', taskId: 't-7', title: 'Fix it', status: 'open' } as unknown as BoardTaskModel;
    const board: BoardModel = { projectId: 'p', project: 'proj', folders: [], tasks: [task], leases: [] };
    act(() => root.render(<><BoardColumns board={board} /><ContextMenuHost /></>));
    rightClick(host.querySelector('[data-task-id="t1"]') as Element);
    await choose('Copy task id');
    expect(copyRefused.get()).toBe('t-7');
  });

  it("a Team chat message's Copy text", async () => {
    browser(true);
    const sender: AgentTileModel = { id: 'n/a', name: 'claude · amber', accent: 'var(--agent-teal)', machine: 'Laptop', machineId: 'laptop', workspace: 'proj', project: 'proj', state: 'working', preview: '' };
    const m = { from: 'claude · amber', fromId: 'n/a', to: 'everyone', body: 'Done with the tests.', atMs: 1000 } as unknown as MessageModel;
    act(() => root.render(<AgentMenuContext.Provider value={{ open: vi.fn() }}><TeamChat messages={[m]} fleet={[sender]} now={2000} /><ContextMenuHost /></AgentMenuContext.Provider>));
    rightClick(host.querySelector('.team-msg') as Element);
    await choose('Copy text');
    expect(copyRefused.get()).toBe('Done with the tests.');
  });

  it("a machine card's Copy machine ID", async () => {
    browser(true);
    const m: MachineModel = { id: 'laptop', name: 'laptop', os: 'linux', online: true, agentsRunning: 0, lastSeenMs: 1000 };
    act(() => root.render(<><NetworkView now={1000} machines={[m]} agents={[]} hubName="h" onStart={vi.fn()} /><ContextMenuHost /></>));
    rightClick(host.querySelector('#machine-laptop') as Element);
    await choose('Copy machine ID');
    expect(copyRefused.get()).toBe('laptop');
  });

  it("a file row's Copy path", async () => {
    browser(true);
    await runItem(pathMenuItems('src/a.rs', {}), 'Copy path');
    expect(copyRefused.get()).toBe('src/a.rs');
  });

  it("the edit menus' Copy and Copy link", async () => {
    browser(true);
    await runItem([copyItem('picked words')], 'Copy');
    expect(copyRefused.get()).toBe('picked words');
    const a = document.createElement('a');
    a.href = 'https://example.test/docs';
    await runItem(linkItems(a), 'Copy link');
    expect(copyRefused.get()).toBe('https://example.test/docs');
  });

  it("the trust command's Copy, which says Copied only when it copied", async () => {
    browser(true);
    act(() => root.render(<TrustCommand command="agora trust abc" />));
    const button = host.querySelector('button') as HTMLButtonElement;
    const before = button.textContent;
    act(() => { button.click(); });
    await settle();
    expect(copyRefused.get()).toBe('agora trust abc');
    expect(button.textContent).toBe(before);
    browser(false);
    act(() => { button.click(); });
    await settle();
    expect(written).toEqual(['agora trust abc']);
    expect(copyRefused.get()).toBeUndefined();
    expect(button.textContent).not.toBe(before);
  });
});
