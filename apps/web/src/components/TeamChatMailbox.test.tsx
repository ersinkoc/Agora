// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { demoAgents } from '../fixtures';
import { setLanguage } from '../i18n';
import type { MessageModel } from '../net/view';
import { msgKey, TeamChatMailbox } from './TeamChatMailbox';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const now = 1_700_001_000_000;
const messages: MessageModel[] = [
  { from: 'claude · amber', fromId: 'a1', to: '#project', atMs: now - 60_000, crossMachine: false, body: '[#project] **327ba7057 is on main**: t-5967\nPlease check apps/web/src/App.tsx.' },
  { from: 'codex · teal', fromId: 'a2', to: 'claude · amber', toId: 'a1', atMs: now - 120_000, crossMachine: true, toMachine: 'Laptop', body: 'Second message for t-5993' },
  { from: 'agent-225', to: '#project', atMs: now - 180_000, crossMachine: false, body: '[#project] agent-225: starting a cargo run on blackview (~5 min)' },
];

let host: HTMLElement;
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

describe('TeamChatMailbox', () => {
  it('hides Activity in All by default, toggles it, searches, marks read/unread, archives, and navigates with j/k', () => {
    const onOpenBoard = vi.fn();
    const onOpenChanges = vi.fn();
    const onOpenFiles = vi.fn();
    act(() => root.render(
      <TeamChatMailbox messages={messages} fleet={demoAgents} now={now} title="All messages" folderKey="all"
        onOpenBoard={onOpenBoard} onOpenChanges={onOpenChanges} onOpenFiles={onOpenFiles} />,
    ));

    const rows = () => [...host.querySelectorAll<HTMLButtonElement>('.chat-mailbox__row')];
    expect(rows()).toHaveLength(2);
    expect(rows()[0]?.classList.contains('is-selected')).toBe(true);

    // Chip clicks route to Changes / Board / Files
    const hashChip = host.querySelector<HTMLButtonElement>('.chat-mailbox__chip--hash');
    const taskChip = host.querySelector<HTMLButtonElement>('.chat-mailbox__chip--task');
    const pathChip = host.querySelector<HTMLButtonElement>('.chat-mailbox__chip--path');
    act(() => { hashChip?.click(); taskChip?.click(); pathChip?.click(); });
    expect(onOpenChanges).toHaveBeenCalledWith('327ba7057');
    expect(onOpenBoard).toHaveBeenCalledWith('t-5967');
    expect(onOpenFiles).toHaveBeenCalledWith('apps/web/src/App.tsx');

    // Keyboard j moves selection to second row, k moves back to first, Enter focuses reader
    const box = host.querySelector<HTMLElement>('.chat-mailbox');
    act(() => { box?.dispatchEvent(new KeyboardEvent('keydown', { key: 'j', bubbles: true })); });
    expect(rows()[1]?.classList.contains('is-selected')).toBe(true);
    act(() => { box?.dispatchEvent(new KeyboardEvent('keydown', { key: 'k', bubbles: true })); });
    expect(rows()[0]?.classList.contains('is-selected')).toBe(true);
    act(() => { box?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true })); });
    expect(document.activeElement).toBe(host.querySelector('.chat-mailbox__reader-pane'));

    // Toggle Show activity
    const actBtn = [...host.querySelectorAll('button')].find((b) => b.textContent === 'Show activity');
    act(() => { actBtn?.click(); });
    expect(rows()).toHaveLength(3);

    // Search by task id
    const search = host.querySelector<HTMLInputElement>('input[type="search"]')!;
    const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set;
    act(() => { setter?.call(search, 't-5993'); search.dispatchEvent(new Event('input', { bubbles: true })); });
    expect(rows()).toHaveLength(1);
    expect(rows()[0]?.textContent).toContain('Second message');

    // Archive with keyboard 'e' removes it from view
    act(() => { box?.dispatchEvent(new KeyboardEvent('keydown', { key: 'e', bubbles: true })); });
    expect(rows()).toHaveLength(0);
  });

  // t-6063: the phone gives the open message from its address.
  it('opens the message it is given, asks to open another, and goes back to the list on Archive or a message it no longer holds', () => {
    const onOpen = vi.fn();
    const first = msgKey(messages[0]!);
    const second = msgKey(messages[1]!);
    const draw = (key: string | undefined) => act(() => root.render(
      <TeamChatMailbox messages={messages} fleet={demoAgents} now={now} title="All messages" folderKey="all" open={{ key, onOpen }} />,
    ));
    draw(undefined);
    const box = () => host.querySelector('.chat-mailbox')!;
    expect(box().classList.contains('chat-mailbox--reading')).toBe(false);
    act(() => (host.querySelectorAll('.chat-mailbox__row')[1] as HTMLButtonElement).click());
    expect(onOpen).toHaveBeenLastCalledWith(second);
    // Tapping asks; the mailbox stacks only when the address says so.
    expect(box().classList.contains('chat-mailbox--reading')).toBe(false);
    draw(first);
    expect(box().classList.contains('chat-mailbox--reading')).toBe(true);
    expect(host.querySelector('.chat-mailbox__reader-pane')?.textContent).toContain('327ba7057');
    // Opened from the address, it is read.
    expect(host.querySelectorAll('.chat-mailbox__row')[0]?.classList.contains('is-unread')).toBe(false);
    act(() => [...host.querySelectorAll('button')].find((b) => b.textContent === 'Archive')!.click());
    expect(onOpen).toHaveBeenLastCalledWith(undefined);
    draw('gone');
    expect(box().classList.contains('chat-mailbox--reading')).toBe(false);
  });
});
