// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { demoAgents } from '../fixtures';
import { setLanguage } from '../i18n';
import type { NoticeRowModel } from '../net/notices';
import type { MessageModel } from '../net/view';
import { TaskRefContext, type TaskRefLookup } from './TaskRef';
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
  // t-6613: the Team chat place and the phone list the notices as the side panel does: by time among the messages, as plain text.
  it('lists notices and flow messages among the messages by time, as plain text, found by the search and never opened', () => {
    // Newest first, as the window gives them (App's noticeRowList).
    const notices: NoticeRowModel[] = [
      { id: 'flow-1', channel: '', project: 'agora', atMs: now - 30_000, title: 'Fix **the** redirect',
        flow: { name: 'triage', text: 'Look at **this**\u202e [link](https://x.test) `code`' } },
      { id: 'same-1', channel: '#review', project: 'agora', atMs: now - 60_000, title: 'Same time as a message' },
      { id: 'mine-1', channel: '', project: 'agora', atMs: now - 150_000, personal: true, title: 'Add a fragment' },
    ];
    const draw = (lang: 'en' | 'tr') => { setLanguage(lang); act(() => root.render(
      <TeamChatMailbox messages={messages} notices={notices} fleet={demoAgents} now={now} title="All messages" folderKey="all" />,
    )); };
    draw('en');
    const order = () => [...host.querySelectorAll('.chat-mailbox__list > *')].map((el) => el.querySelector('[data-notice-id]')?.getAttribute('data-notice-id') ?? (el.matches('.chat-mailbox__row') ? 'm' : '?'));
    // Newest first; a notice goes before a message of the same time. The Activity message is hidden in All, as before.
    expect(order()).toEqual(['flow-1', 'same-1', 'm', 'm', 'mine-1']);
    const flow = host.querySelector('[data-notice-id="flow-1"]')!;
    expect(flow.textContent).toContain('Flow triage');
    expect(flow.textContent).toContain('to you');
    // Plain text: no markup is drawn, and the direction mark is gone.
    expect(flow.querySelector('strong, a, code')).toBeNull();
    expect(flow.textContent).not.toContain('\u202e');
    expect(host.querySelector('[data-notice-id="mine-1"]')?.textContent).toContain('A task you gave');
    // A notice is read where it stands: it is no message to open, and j/k step over it.
    expect(host.querySelectorAll('.chat-mailbox__row')).toHaveLength(2);
    expect(host.querySelector('[data-notice-id="flow-1"]')?.closest('button')).toBeNull();
    // The search finds a notice by its words, and leaves the messages that do not match.
    const search = host.querySelector<HTMLInputElement>('.chat-mailbox__search input')!;
    const type = (v: string) => act(() => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(search, v);
      search.dispatchEvent(new Event('input', { bubbles: true }));
    });
    type('fragment');
    expect(order()).toEqual(['mine-1']);
    type('nothing like it');
    expect(host.querySelector('.chat-mailbox__list')?.textContent).toContain('No messages');
    type('');
    // Notices alone are a list, not the empty state.
    act(() => root.render(<TeamChatMailbox messages={[]} notices={notices.slice(0, 1)} fleet={demoAgents} now={now} title="All messages" folderKey="all" />));
    expect(order()).toEqual(['flow-1']);
    // Turkish draws the same rows in its words.
    act(() => root.render(<TeamChatMailbox messages={messages} notices={notices} fleet={demoAgents} now={now} title="All messages" folderKey="all" />));
    draw('tr');
    expect(host.querySelector('[data-notice-id="flow-1"]')?.textContent).not.toContain('to you');
    expect(order()).toEqual(['flow-1', 'same-1', 'm', 'm', 'mine-1']);
  });

  it('clears reading, selection, and search query when folderKey changes', async () => {
    await act(async () => root.render(
      <TeamChatMailbox messages={messages} fleet={demoAgents} now={now} title="All messages" folderKey="all" />,
    ));
    const row = host.querySelector<HTMLButtonElement>('[role="option"]');
    expect(row).not.toBeNull();
    await act(async () => { row!.click(); });
    expect(host.querySelector('.chat-mailbox')?.classList.contains('chat-mailbox--reading')).toBe(true);
    expect(host.querySelector('.chat-mailbox')?.classList.contains('chat-mailbox--picked')).toBe(true);

    await act(async () => root.render(
      <TeamChatMailbox messages={messages} fleet={demoAgents} now={now} title="To me" folderKey="to-me" />,
    ));
    expect(host.querySelector('.chat-mailbox')?.classList.contains('chat-mailbox--reading')).toBe(false);
    expect(host.querySelector('.chat-mailbox')?.classList.contains('chat-mailbox--picked')).toBe(false);
  });

  // t-10952: a number the window knows opens that task's details, as in the window's other readers; any other still opens the Board.
  it('opens a task the window knows from its number, in the room\'s project, and the Board for any other', () => {
    const open = vi.fn();
    const asked: [string, string | undefined][] = [];
    const lookup: TaskRefLookup = (number, project) => {
      asked.push([number, project]);
      return number === 't-5967' || number === 't-1797656984306001' ? { title: `Task ${number}`, open } : undefined;
    };
    const onOpenBoard = vi.fn();
    const said: MessageModel[] = [{ from: 'claude · amber', fromId: 'a1', to: '#project', atMs: now - 60_000, crossMachine: false,
      body: '[#project] Please start with t-5967, then t-1797656984306001 and t-12; the draft is in t-5967.md and src/t-5967 has the old one.' }];
    act(() => root.render(
      <TaskRefContext.Provider value={lookup}>
        <TeamChatMailbox messages={said} fleet={demoAgents} now={now} title="Room" folderKey="all" roomProjectId="id:shop" onOpenBoard={onOpenBoard} />
      </TaskRefContext.Provider>,
    ));
    // Three chips: `t-5967.md` and `src/t-5967`, part of a name and a path, stay text, as in the window's other readers.
    const chips = [...host.querySelectorAll<HTMLButtonElement>('.chat-mailbox__body .chat-mailbox__chip--task')];
    expect(chips.map((c) => [c.textContent, c.getAttribute('data-task-ref')])).toEqual([
      ['t-5967', 't-5967'], ['t-1797656984306001', 't-1797656984306001'], ['t-12', null]]);
    expect(chips[0]?.getAttribute('aria-label')).toBe('Open t-5967: Task t-5967');
    expect(asked.every(([, project]) => project === 'id:shop')).toBe(true);
    act(() => chips[1]?.click());
    expect(open).toHaveBeenCalledTimes(1);
    expect(onOpenBoard).not.toHaveBeenCalled();
    act(() => chips[2]?.click());
    expect(onOpenBoard).toHaveBeenCalledWith('t-12');
    expect(open).toHaveBeenCalledTimes(1);
  });
});
