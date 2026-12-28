// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { demoAgents } from '../fixtures';
import { setLanguage } from '../i18n';
import type { NoticeRowModel } from '../net/notices';
import type { MessageModel } from '../net/view';
import { TaskRefContext, type TaskRefLookup } from './TaskRef';
import { messageKeys, msgKey, TeamChatMailbox } from './TeamChatMailbox';
import { markMine, setTeamChatPostAccess } from '../net/teamChatPost';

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
  it('gives the subject its own row and starts each newly opened message at the top', () => {
    const subject = 'Reconnect the command palette while disconnected and keep the open project in view';
    act(() => root.render(<TeamChatMailbox messages={[{ ...messages[0]!, body: subject + '\nDetails' }, messages[1]!]}
      fleet={demoAgents} now={now} title="Room" facts="Two agents" folderKey="room" />));
    const [first, second] = host.querySelectorAll<HTMLButtonElement>('.chat-mailbox__row');
    act(() => first!.click());
    const reader = host.querySelector<HTMLElement>('.chat-mailbox__reader-pane')!;
    expect(reader.querySelector('.chat-mailbox__reader-head > h3')?.textContent).toBe(subject);
    expect(host.querySelector('.chat-mailbox__title h2')?.textContent).toBe('Room');
    expect(host.querySelector('.chat-mailbox__title p')?.textContent).toBe('Two agents');
    reader.scrollTop = 175;
    act(() => second!.click());
    expect(reader.scrollTop).toBe(0);
    expect(reader.querySelector('h3')?.textContent).toContain('Second message');
  });

  it('follows a project only while its message is open, including after a new arrival', () => {
    setTeamChatPostAccess({ post: async () => ({ messageId: 'p-1', delivered: 1 }) });
    try {
      const draw = (items: MessageModel[]) => act(() => root.render(
        <TeamChatMailbox messages={items} fleet={demoAgents} now={now} title="All" folderKey="all" />,
      ));
      const to = () => host.querySelector('[data-team-to]')?.textContent;
      draw(messages);
      expect(to()).toBe('Choose');
      act(() => host.querySelector<HTMLButtonElement>('.chat-mailbox__row')!.click());
      expect(to()).toContain('Everyone in');
      act(() => host.querySelector<HTMLButtonElement>('.chat-mailbox__reader-toolbar button')!.click());
      act(() => host.querySelector<HTMLButtonElement>('.chat-mailbox__back')!.click());
      expect(host.querySelector('[data-team-reply]')?.textContent).toContain('327ba7057');
      act(() => host.querySelector<HTMLButtonElement>('[data-team-reply-cancel]')!.click());
      expect(to()).toBe('Choose');
      draw([{ ...messages[0]!, fromId: 'a4', atMs: now }, ...messages]);
      expect(to()).toBe('Choose');
    } finally {
      setTeamChatPostAccess(undefined);
    }
  });

  it('does not reply or archive before a deliberate selection', () => {
    setTeamChatPostAccess({ post: async () => ({ messageId: 'p-1', delivered: 1 }) });
    try {
      act(() => root.render(<TeamChatMailbox messages={messages} fleet={demoAgents} now={now} title="All" folderKey="all" />));
      const box = host.querySelector<HTMLElement>('.chat-mailbox')!;
      box.focus();
      const press = (key: string) => act(() => { box.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true })); });
      press('r');
      expect.soft(document.activeElement).toBe(box);
      press('e');
      expect(host.querySelectorAll('.chat-mailbox__row')).toHaveLength(2);
      press('Enter');
      expect(host.querySelector('.chat-mailbox--reading')).not.toBeNull();
    } finally {
      setTeamChatPostAccess(undefined);
    }
  });

  it('returns focus to the next message after archiving from the reader', () => {
    act(() => root.render(<TeamChatMailbox messages={messages} fleet={demoAgents} now={now} title="All" folderKey="all" />));
    const [first, second] = host.querySelectorAll<HTMLButtonElement>('.chat-mailbox__row');
    act(() => first!.click());
    const archive = [...host.querySelectorAll('button')].find((b) => b.textContent === 'Archive')!;
    archive.focus();
    act(() => archive.click());
    expect(document.activeElement).toBe(second);
    expect(second?.getAttribute('aria-selected')).toBe('true');
  });

  it('opens the focused row and restores its focus, selection and list position on Escape or Back', () => {
    act(() => root.render(<TeamChatMailbox messages={messages} fleet={demoAgents} now={now} title="All" folderKey="all" />));
    const box = host.querySelector<HTMLElement>('.chat-mailbox')!;
    const list = host.querySelector<HTMLElement>('.chat-mailbox__list')!;
    const row = list.querySelectorAll<HTMLButtonElement>('.chat-mailbox__row')[1]!;
    const key = (name: string) => act(() => {
      document.activeElement?.dispatchEvent(new KeyboardEvent('keydown', { key: name, bubbles: true }));
    });
    list.scrollTop = 137;
    row.focus();
    for (const action of ['Escape', 'Back']) {
      expect(box.classList.contains('chat-mailbox--reading')).toBe(false);
      key('Enter');
      expect(document.activeElement).toBe(host.querySelector('.chat-mailbox__reader-pane'));
      list.scrollTop = 320;
      expect(box.classList.contains('chat-mailbox--reading')).toBe(true);
      if (action === 'Escape') key('Escape');
      else act(() => host.querySelector<HTMLButtonElement>('.chat-mailbox__back')!.click());
      expect(document.activeElement).toBe(row);
      expect(row.getAttribute('aria-selected')).toBe('true');
      expect(box.classList.contains('chat-mailbox--reading')).toBe(false);
      expect(host.querySelector('.chat-mailbox__list')?.scrollTop).toBe(137);
    }
  });

  it('drops a leading bullet and inline code marks only in the preview', () => {
    const message = { ...messages[0]!, body: 'Notes\n- Added `item`' };
    act(() => root.render(<TeamChatMailbox messages={[message]} fleet={[]} now={now} title="All" folderKey="all" />));
    expect(host.querySelector('.chat-mailbox__preview')?.textContent).toBe('Added item');
    expect(host.querySelector('.chat-mailbox__ul li code')?.textContent).toBe('item');
    expect(message.body).toBe('Notes\n- Added `item`');
  });

  it('keeps sender and message markup as text in the list and the reader', () => {
    const message = { ...messages[0]!, from: '<em>sender</em>', body: '<img src=x>' };
    act(() => root.render(<TeamChatMailbox messages={[message]} fleet={[]} now={now} title="All" folderKey="all" />));
    const row = host.querySelector<HTMLButtonElement>('.chat-mailbox__row')!;
    act(() => row.click());
    for (const pane of [row, host.querySelector('.chat-mailbox__reader-pane')!]) {
      expect(pane.querySelector('bdi')?.textContent).toContain(message.from);
      expect(pane.textContent).toContain(message.body);
      expect(pane.querySelector('em, img')).toBeNull();
    }
  });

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

    // Show activity is one switch (t-11057), off at first.
    const actBtn = host.querySelector<HTMLButtonElement>('[data-chat-activity] button[role="switch"]')!;
    expect(actBtn.getAttribute('aria-checked')).toBe('false');
    expect(actBtn.getAttribute('aria-labelledby') && document.getElementById(actBtn.getAttribute('aria-labelledby')!)?.textContent).toBe('Show activity');
    act(() => { actBtn.click(); });
    expect(rows()).toHaveLength(3);

    // Search by task id
    const search = host.querySelector<HTMLInputElement>('input[type="search"]')!;
    const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set;
    act(() => { setter?.call(search, 't-5993'); search.dispatchEvent(new Event('input', { bubbles: true })); });
    expect(rows()).toHaveLength(1);
    expect(rows()[0]?.textContent).toContain('Second message');

    // Filtering out the old selection does not implicitly select the remaining row.
    act(() => { box?.dispatchEvent(new KeyboardEvent('keydown', { key: 'e', bubbles: true })); });
    expect(rows()).toHaveLength(1);
    act(() => rows()[0]!.click());
    // Archive with keyboard 'e' removes it from view
    act(() => { box?.dispatchEvent(new KeyboardEvent('keydown', { key: 'e', bubbles: true })); });
    expect(rows()).toHaveLength(0);
  });

  // CI 50530537344: an agent's messages to one place in one millisecond share their time, sender and recipient. Each keeps its own row as
  // they arrive (twelve, three a millisecond, once drew 26 rows), newest first, and reading one leaves the others unread.
  it('keeps one row for each of an agent\'s messages in one millisecond, as they arrive', () => {
    const said = Array.from({ length: 12 }, (_, i): MessageModel => ({
      from: 'claude · amber', fromId: 'a1', to: 'codex · teal', toId: 'a2', atMs: now - 1000 + Math.floor(i / 3), crossMachine: false,
      body: `side message ${String(i + 1).padStart(2, '0')}`,
    }));
    const shown: MessageModel[] = [];
    for (const m of said) {
      shown.unshift(m);
      const list = [...shown];
      act(() => root.render(<TeamChatMailbox messages={list} fleet={demoAgents} now={now} title="All messages" folderKey="all" />));
    }
    const rows = () => [...host.querySelectorAll<HTMLButtonElement>('.chat-mailbox__list .chat-mailbox__row')];
    expect(rows().map((r) => r.querySelector('.chat-mailbox__subject')?.textContent)).toEqual([...said].reverse().map((m) => m.body));
    // Each message's key comes from its own words, not its place: twelve messages in four milliseconds keep twelve distinct keys.
    const newestFirst = [...said].reverse();
    expect(new Set(messageKeys(newestFirst).values()).size).toBe(12);
    expect(messageKeys(newestFirst).get(said[0]!)).toBe(msgKey(said[0]!));
    expect(messageKeys(newestFirst).get(said[1]!)).toBe(msgKey(said[1]!));
    act(() => rows()[2]!.click());
    expect(rows()[2]!.classList.contains('is-unread')).toBe(false);
    expect(rows()[3]!.classList.contains('is-unread')).toBe(true);
    // A newer message in the same millisecond as the one read takes a new key: the read one stays read, the new one comes unread.
    const late: MessageModel = { ...said[11]!, body: 'side message 13' };
    const list = [late, ...newestFirst];
    act(() => root.render(<TeamChatMailbox messages={list} fleet={demoAgents} now={now} title="All messages" folderKey="all" />));
    expect(rows()).toHaveLength(13);
    expect(rows()[0]!.classList.contains('is-unread')).toBe(true);
    expect(rows()[3]!.querySelector('.chat-mailbox__subject')?.textContent).toBe('side message 10');
    expect(rows()[3]!.classList.contains('is-unread')).toBe(false);
  });

  // The held history drops its oldest at 50 messages (net/view.ts), and windows slice it to different limits. A read mark, an archive
  // or a phone address must still name the same message after an older one in the same millisecond leaves.
  it("keeps a message's key when an older message in the same millisecond leaves the held history", () => {
    const oldest: MessageModel = { from: 'a1', to: 'a2', atMs: now, crossMachine: false, body: 'first' };
    const survivor: MessageModel = { from: 'a1', to: 'a2', atMs: now, crossMachine: false, body: 'second' };
    const newest: MessageModel = { from: 'a1', to: 'a2', atMs: now, crossMachine: false, body: 'third' };
    const before = messageKeys([newest, survivor, oldest]);
    expect(new Set(before.values()).size).toBe(3);

    const after = messageKeys([newest, survivor]);
    expect(new Set(after.values()).size).toBe(2);
    expect(after.get(survivor)).toBe(before.get(survivor));

    const later: MessageModel = { from: 'a1', to: 'a2', atMs: now, crossMachine: false, body: 'fourth' };
    expect(messageKeys([later, newest, survivor, oldest]).get(survivor)).toBe(before.get(survivor));

    // Byte-identical messages still keep their own rows.
    const twin: MessageModel = { ...survivor };
    expect(new Set(messageKeys([twin, survivor]).values()).size).toBe(2);
  });

  it('keeps read and archived marks on the same bodies when the oldest row leaves', () => {
    const burst = ['newest', 'archived', 'read', 'oldest'].map((body) => ({ ...messages[1]!, body }));
    const draw = (list: MessageModel[]) => act(() => root.render(
      <TeamChatMailbox messages={list} fleet={demoAgents} now={now} title="All messages" folderKey="all" />,
    ));
    const rows = () => [...host.querySelectorAll<HTMLButtonElement>('.chat-mailbox__list .chat-mailbox__row')];
    draw(burst);
    act(() => rows()[2]!.click());
    act(() => rows()[1]!.click());
    act(() => [...host.querySelectorAll('button')].find((b) => b.textContent === 'Archive')!.click());
    draw(burst.slice(0, -1).map((m) => ({ ...m })));
    expect(rows().map((r) => r.querySelector('.chat-mailbox__subject')?.textContent)).toEqual(['newest', 'read']);
    expect(rows().map((r) => r.classList.contains('is-unread'))).toEqual([true, false]);
  });

  it('keeps an existing person id and counts identical messages from the oldest', () => {
    const first = messages[0]!;
    const copy = { ...first };
    const keys = messageKeys([copy, first]);
    expect(keys.get(first)).toBe(msgKey(first));
    expect(keys.get(copy)).toBe(`${msgKey(first)}~2`);
    expect(msgKey({ ...first, person: { projectId: 'p', personId: 'owner', messageId: 'tcm-1', name: '', delivered: 1 } })).toBe('p:tcm-1');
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
    expect(host.querySelector('.chat-mailbox__list')?.textContent).toContain('No message matches');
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

  // t-11057 (ADR-0024 Amendment C rules 2 and 6): the filters are chips above the messages, of whatever is open; Mark all read shows only
  // while something is unread; each empty list says what would be in it.
  it('filters by its chips, offers Mark all read only while something is unread, and says what an empty view would hold', () => {
    const mine: MessageModel = { from: 'you', to: 'claude · amber', toId: 'a1', atMs: now - 30_000, crossMachine: false, body: 'Please look again?',
      person: { projectId: 'p', personId: 'owner', messageId: 'tcm-own', name: '', delivered: 1 } };
    markMine('tcm-own');
    const asks: MessageModel = { from: 'codex · teal', fromId: 'a2', to: 'you', atMs: now - 40_000, crossMachine: false, body: 'OK to push the fix?' };
    const draw = (props: Partial<Parameters<typeof TeamChatMailbox>[0]> = {}) => act(() => root.render(
      <TeamChatMailbox messages={[mine, asks, ...messages]} fleet={demoAgents} now={now} title="All messages" folderKey="all" {...props} />));
    draw();
    const chips = () => [...host.querySelectorAll<HTMLButtonElement>('.chat-mailbox__filters [role="radio"]')];
    const subjects = () => [...host.querySelectorAll('.chat-mailbox__row .chat-mailbox__subject')].map((x) => x.textContent);
    expect(chips().map((c) => c.textContent)).toEqual(['All', 'To me', 'From me', 'Needs a reply']);
    expect(chips()[0]?.getAttribute('aria-checked')).toBe('true');
    expect(subjects()).toHaveLength(4);
    act(() => chips()[3]!.click());
    expect(subjects()).toEqual(['OK to push the fix?']);
    act(() => chips()[1]!.click());
    expect(subjects()).not.toContain('Please look again?');
    act(() => chips()[0]!.click());
    // Mark all read: shown while a message others wrote is unread, gone once all are read.
    const markAll = () => host.querySelector<HTMLButtonElement>('[data-chat-mark-all]');
    expect(markAll()).not.toBeNull();
    act(() => markAll()!.click());
    expect(markAll()).toBeNull();
    // An old filter address opens on its chip; another opens on its own.
    draw({ filter: 'needs-reply' });
    expect(chips()[3]?.getAttribute('aria-checked')).toBe('true');
    expect(subjects()).toEqual(['OK to push the fix?']);
    draw({ filter: 'all', activity: true });
    expect(host.querySelector('[data-chat-activity] [role="switch"]')?.getAttribute('aria-checked')).toBe('true');
    // Empty views, each in its own words.
    const said = () => host.querySelector('.chat-mailbox__list')?.textContent ?? '';
    act(() => root.render(<TeamChatMailbox messages={[messages[2]!]} fleet={demoAgents} now={now} title="All messages" folderKey="all" />));
    expect(said()).toContain('Only activity so far');
    act(() => root.render(<TeamChatMailbox messages={[]} fleet={demoAgents} now={now} title="r" folderKey="room:p" scope="room" />));
    expect(said()).toContain('Nobody has written in this room yet');
    act(() => root.render(<TeamChatMailbox messages={[]} fleet={demoAgents} now={now} title="t" folderKey="talk:a" scope="talk" />));
    expect(said()).toContain('These two haven');
    act(() => root.render(<TeamChatMailbox messages={[]} fleet={demoAgents} now={now} title="All messages" folderKey="all" filter="from-me" />));
    expect(said()).toContain('You haven');
    expect(host.querySelector('[data-chat-mark-all]')).toBeNull();
  });

  it('lists only a flow\'s notice under To me, and none under From me or Needs a reply (t-6613, t-11057)', () => {
    const notices: NoticeRowModel[] = [
      { id: 'flow-1', channel: '', project: 'p1', atMs: now, title: 'T', flow: { name: 'triage', text: 'Look at it' } },
      { id: 'mine-1', channel: '', project: 'p1', atMs: now - 1, personal: true, title: 'Mine' },
    ];
    const ids = (filter: 'all' | 'to-me' | 'from-me' | 'needs-reply') => {
      act(() => root.render(<TeamChatMailbox messages={messages} notices={notices} fleet={demoAgents} now={now} title="All messages" folderKey="all" filter={filter} />));
      return [...host.querySelectorAll('[data-notice-id]')].map((n) => n.getAttribute('data-notice-id'));
    };
    expect(ids('all')).toEqual(['flow-1', 'mine-1']);
    expect(ids('to-me')).toEqual(['flow-1']);
    expect(ids('from-me')).toEqual([]);
    expect(ids('needs-reply')).toEqual([]);
  });

  // t-11057: one name for the project's channel: a post to #project went to Everyone in its project, never "#project".
  it('names a post to the project channel by its room, never with the hash', () => {
    act(() => root.render(<TeamChatMailbox messages={messages} fleet={demoAgents} now={now} title="All messages" folderKey="all" activity />));
    const to = [...host.querySelectorAll('.chat-mailbox__to')].map((x) => x.textContent ?? '');
    expect(to).toHaveLength(3);
    expect(to.some((x) => x.includes('#'))).toBe(false);
    const project = demoAgents.find((a) => a.id === 'a1')?.project;
    expect(to[0]).toBe(`→ Everyone in ${project}`);
    // A channel the window cannot place keeps its name, without the hash.
    expect(to[2]).toBe('→ project');
  });

  it('an agent in a message opens on the machine it was written on, and what opens nothing is text (F518763)', () => {
    const base = demoAgents[0]!;
    const fleet = [{ ...base, id: 'desk/agent-7', name: 'one' }, { ...base, id: 'my-laptop.local/agent-7', name: 'two' }];
    const onOpenAgent = vi.fn();
    const m: MessageModel = { from: 'two', fromId: 'my-laptop.local/agent-7', to: '#project', atMs: now, crossMachine: false, body: 'ask agent-7, desk/agent-7 or agent-99\nabout apps/web/a.ts' };
    act(() => root.render(<TeamChatMailbox messages={[m]} fleet={fleet} now={now} title="All" folderKey="all" onOpenAgent={onOpenAgent} />));
    const chips = [...host.querySelectorAll<HTMLButtonElement>('.chat-mailbox__reader-pane .chat-mailbox__chip')];
    expect(chips.map((c) => c.textContent)).toEqual(['agent-7', 'desk/agent-7']);
    act(() => chips.forEach((c) => c.click()));
    expect(onOpenAgent.mock.calls).toEqual([['my-laptop.local/agent-7'], ['desk/agent-7']]);
    expect(host.textContent).toContain('agent-99');
    expect(host.textContent).toContain('about apps/web/a.ts');
  });

  it('says at the end of the list that older messages are not here (F518766)', () => {
    const draw = (oldest?: number) => act(() => root.render(<TeamChatMailbox messages={messages} fleet={demoAgents} now={now} title="All" folderKey="all" {...(oldest ? { oldest } : {})} />));
    draw();
    expect(host.querySelector('[data-chat-oldest]')).toBeNull();
    draw(50);
    expect(host.querySelector('.chat-mailbox__list')?.lastElementChild?.textContent).toBe('The latest 50 messages of all rooms are kept here. Older ones are not shown or searched.');
  });
});
