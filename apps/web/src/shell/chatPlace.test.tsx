// @vitest-environment jsdom
// t-4360 (R4-4, the round 3 close audit's gap 4): Team chat's second area lists All messages, then the rooms (a project's Everyone, with
// how many messages its agents have not read), then the conversations between two agents (with when the last came). A row chooses what
// the main area shows, and the crumb names it. The place sees every message the window holds, not only the sidebar's 5 newest.
import { readFileSync } from 'node:fs';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { demoAgents, demoMachines, demoMessages } from '../fixtures';
import { setLanguage, t } from '../i18n';
import type { PanelState } from '../layout/panels';
import type { HostActions } from '../layout/builtinPanels';
import { setChatFocus } from '../components/chatFocus';
import { teamUnread } from '../components/UnreadChip';
import { setTeamChatPostAccess } from '../net/teamChatPost';
import { roomKey, talkKey } from '../net/chatRooms';
import type { MachineModel, MessageModel } from '../net/view';
import type { NoticeRowModel } from '../net/notices';
import { chatFolderView } from './ChatPlace';
import { PLACES } from './places';
import { Shell } from './Shell';
import type { PlaceProps } from './place';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => {
  setLanguage('en');
  setChatFocus(undefined);
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  setChatFocus(undefined);
});

// An older message the sidebar's 5 newest no longer hold: codex · teal (a2) to claude · amber (a1), in api-tests.
const older: MessageModel = { from: 'codex · teal', fromId: 'a2', to: 'claude · amber', toId: 'a1', atMs: Date.now() - 60 * 60_000, crossMachine: true, body: 'The old fixture is gone.' };
const held = [...demoMessages, older];
const draw = (item: string | undefined, go = vi.fn(), heldMessages: readonly MessageModel[] | undefined = held) => {
  const state: PanelState = { fleet: demoAgents, machines: demoMachines as MachineModel[], approvals: [], attention: [], changed: [], messages: demoMessages, boards: [], projects: [], now: Date.now(), link: 'live' };
  const props: PlaceProps = { state, sources: {}, actions: { openAgent: () => {} } as unknown as HostActions, nav: { place: 'chat', item, go },
    host: { workspace: () => null, panel: () => null, agentList: () => null, ...(heldMessages ? { heldMessages } : {}) } };
  act(() => root.render(<Shell places={PLACES} props={props} start={null} end={null} onSide={() => {}} />));
  return go;
};
const rows = () => [...host.querySelectorAll<HTMLElement>('aside.shell-side .shell-list > button, aside.shell-side .shell-list > [role="button"], aside.shell-side .shell-list > div:not(.shell-group-label)')];
const bodies = () => [...host.querySelectorAll('main .chat-mailbox__row')].map((r) => r.textContent ?? '');
const crumb = () => host.querySelector('.shell-crumb')?.textContent ?? '';

describe('Team chat’s second area', () => {
  it('lists All messages, the rooms with their unread, then the conversations between two agents', () => {
    draw(undefined);
    const text = rows().map((r) => r.textContent ?? '');
    expect(text[0]).toContain('All messages');
    // agent-272's read (t-11057): All messages counts the unread by the badge's rule, the number the icon bar shows.
    expect(text[0]).toContain(t('agent-unread', { count: teamUnread(demoAgents) }));
    expect(text).toEqual(expect.arrayContaining([expect.stringContaining('Everyone in login-fix'), expect.stringContaining('Everyone in ui-polish')]));
    // t-4476: wrongstack · rose's 2 unread are claude · amber's two direct messages: its conversation's, not ui-polish's room.
    expect(text.find((s) => s.includes('Everyone in ui-polish'))).not.toContain('unread');
    expect(text.find((s) => s.includes('claude · amber and wrongstack · rose'))).toContain('2 unread');
    expect(text).toEqual(expect.arrayContaining([expect.stringContaining('claude · amber and wrongstack · rose'), expect.stringContaining('claude · amber and codex · teal')]));
    const lastRoom = text.map((s) => s.includes('Everyone in')).lastIndexOf(true);
    expect(text.findIndex((s) => s.includes(' and '))).toBeGreaterThan(lastRoom);
    expect(rows()[0]?.getAttribute('aria-current')).toBeTruthy();
  });

  it('lists an empty room by name (t-5392)', () => {
    draw(undefined);
    const empty = rows().find((r) => r.textContent?.includes('Everyone in ui-polish'));
    expect(empty?.querySelector('[data-chat-room]')?.textContent).toBe('Everyone in ui-polish');
  });

  it('keeps a room’s or a conversation’s name on one line, cut by the row, the whole name in its title (t-11057, was t-4667)', () => {
    const css = readFileSync('src/shell/shell.css', 'utf8').replace(/\s+/g, ' ');
    const rule = /\[data-chat-room\] b, \[data-chat-talk\] b \{([^}]*)\}/.exec(css)?.[1] ?? '';
    expect(rule).not.toContain('white-space: normal');
    expect(rule).not.toContain('line-clamp');
    draw(undefined);
    const talk = rows().find((r) => r.textContent?.includes('claude · amber and wrongstack · rose'));
    expect(talk?.querySelector('[data-chat-talk]')?.getAttribute('title')).toBe('claude · amber and wrongstack · rose');
    expect(talk?.querySelector('.kit-row__label')).not.toBeNull();
  });

  it('chooses a room for the main area, which shows only its project’s messages, and the crumb names it', () => {
    const go = draw(undefined);
    act(() => rows().find((r) => r.textContent?.includes('Everyone in api-tests'))?.click());
    expect(go).toHaveBeenCalledWith('chat', roomKey('demo-api-tests'));
    draw(roomKey('demo-api-tests'), go);
    expect(bodies().join('\n')).toContain('The API tests pass');
    expect(bodies().join('\n')).not.toContain('focus ring');
    expect(crumb()).toContain('Everyone in api-tests');
  });

  it('shows a conversation’s messages, older ones the sidebar no longer holds included', () => {
    const go = draw(talkKey('a1', 'a2'));
    expect(bodies()).toHaveLength(2);
    expect(bodies().join('\n')).toContain('The old fixture is gone.');
    expect(crumb()).toContain('claude · amber and codex · teal');
    expect(go).not.toHaveBeenCalled();
  });

  it('keeps the unread chip’s choice: the messages written to that agent, under a row that says so', () => {
    setChatFocus('a4');
    draw('a4');
    expect(rows().find((r) => r.getAttribute('aria-current'))?.textContent).toContain('Messages to wrongstack · rose');
    expect(bodies()).toHaveLength(2);
  });

  it('heads the main area with what it shows and who is in it, and opens the selected message in the reading pane', () => {
    draw(roomKey('demo-login'));
    expect(host.querySelector('main .chat-mailbox__title')?.textContent).toBe('Everyone in login-fix3 agents on 2 machines');
    const items = bodies();
    expect(items[0]).toContain('The login form is merged');
    expect(items.at(-1)).toContain('I am taking src/auth.rs');
    expect(host.querySelector('main .chat-mailbox__reader-pane')?.textContent).toContain('The login form is merged');
    draw(talkKey('a1', 'a2'));
    expect(host.querySelector('main .chat-mailbox__title')?.textContent).toBe('claude · amber and codex · tealLaptop · Build server');
  });

  // t-4360 slice b: a room's composer writes to its Everyone; a conversation is two agents', so it has none.
  it('pins the composer under the reading pane: the room’s Everyone in a room, none in a conversation', () => {
    setTeamChatPostAccess({ post: async () => ({ messageId: 'p-1', delivered: 1 }) } as unknown as Parameters<typeof setTeamChatPostAccess>[0]);
    try {
      const composer = () => host.querySelector('main .chat-mailbox__compose form.team-composer');
      draw(undefined);
      expect(composer()).not.toBeNull();
      draw(roomKey('demo-api-tests'));
      expect(composer()?.querySelector('[data-team-to]')?.textContent).toBe('Everyone in api-tests');
      draw(talkKey('a1', 'a2'));
      expect(composer()).toBeNull();
      draw('a4');
      expect(composer()).not.toBeNull();
    } finally {
      setTeamChatPostAccess(undefined);
    }
  });

  it('falls back to All messages when the chosen room or conversation is gone', () => {
    draw(talkKey('a1', 'gone'));
    expect(host.querySelector('main .chat-mailbox__title')?.textContent).toBe('All messages');
  });
  // t-6613: a flow's message is addressed to the person, so To me lists it; an accepted task's notice stays in All messages and the room.
  it('lists a flow’s message in To me and All messages, and an accepted task’s notice in All messages only', () => {
    const notices: NoticeRowModel[] = [
      { id: 'flow-1', channel: '', project: 'p1', atMs: 3, title: 'T', flow: { name: 'triage', text: 'Look at it' } },
      { id: 'mine-1', channel: '', project: 'p1', atMs: 2, personal: true, title: 'Mine' },
    ];
    // t-11057: an old filter folder's address is All messages with that chip on (the mailbox filters the notices by its chip).
    const view = (item: string | undefined) => chatFolderView(item, demoAgents, demoMessages, notices);
    expect(view(undefined).shownNotices.map((n) => n.id)).toEqual(['flow-1', 'mine-1']);
    for (const filter of ['to-me', 'from-me', 'needs-reply'] as const) {
      expect(view(filter)).toMatchObject({ folderKey: 'all', filter, activity: false, scope: 'all' });
    }
    expect(view('activity')).toMatchObject({ folderKey: 'all', filter: 'all', activity: true });
    expect(view('chan:#project')).toMatchObject({ folderKey: 'all', scope: 'all' });
    expect(view('chan:project')).toMatchObject({ folderKey: 'all', scope: 'all' });
  });
});
