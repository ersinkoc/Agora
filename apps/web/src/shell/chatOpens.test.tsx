// @vitest-environment jsdom
// t-4421 (UI round 5, R5-4; the round 4 close audit's gap 6, frame `chat`): Team chat opens on the room chosen last in this browser,
// else (t-11596) on the room of the project the window is filtered to, else on All messages: never on an unread thread, so the composer
// is always there. All messages chosen by hand stays chosen; the unread chip's choice
// of an agent is kept. A room whose agents all work on one machine does not tag each message with a machine; a room across machines,
// and All messages, still do.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { demoAgents, demoMachines, demoMessages } from '../fixtures';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import type { PanelState } from '../layout/panels';
import type { HostActions } from '../layout/builtinPanels';
import { setChatFocus } from '../components/chatFocus';
import { roomKey, talkKey } from '../net/chatRooms';
import type { MachineModel } from '../net/view';
import { PLACES } from './places';
import { chatOpensOn } from './ChatPlace';
import { Shell } from './Shell';
import type { PlaceProps } from './place';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => {
  setLanguage('en');
  setChatFocus(undefined);
  localStorage.clear();
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  setChatFocus(undefined);
  localStorage.clear();
});

const draw = (item: string | undefined, go = vi.fn(), fleet: readonly AgentTileModel[] = demoAgents, project?: string) => {
  const state: PanelState = { fleet: [...fleet], machines: demoMachines as MachineModel[], approvals: [], attention: [], changed: [], messages: demoMessages, boards: [], projects: [], now: Date.now(), link: 'live' };
  const props: PlaceProps = { state, sources: {}, actions: { openAgent: () => {} } as unknown as HostActions, nav: { place: 'chat', item, go },
    host: { workspace: () => null, panel: () => null, agentList: () => null, heldMessages: demoMessages, ...(project ? { project: { id: project, choose: () => {} } } : {}) } };
  act(() => root.render(<Shell places={PLACES} props={props} start={null} end={null} onSide={() => {}} />));
  return go;
};
const row = (text: string) => [...host.querySelectorAll<HTMLElement>('aside.shell-side .shell-list > *')].find((r) => r.textContent?.includes(text));
const tags = () => [...host.querySelectorAll('main .chat-mailbox__machine')].map((x) => x.textContent ?? '');

describe('Team chat opens', () => {
  it('on All messages, not on the unread conversation, when nothing was chosen before', () => {
    // t-11596: wrongstack · rose's 2 unread are claude · amber's direct messages, a thread with no composer: it stays a row with its count.
    const go = draw(undefined);
    expect(go).not.toHaveBeenCalled();
    expect(row('claude · amber and wrongstack · rose')?.textContent).toContain('2 unread');
  });

  it('on the room of the project the window is filtered to', () => {
    const go = draw(undefined, vi.fn(), demoAgents, 'demo-api-tests');
    expect(go).toHaveBeenCalledWith('chat', roomKey('demo-api-tests'), true);
  });

  it('on All messages when the filtered project has no room', () => {
    const go = draw(undefined, vi.fn(), demoAgents, 'no-such-project');
    expect(go).not.toHaveBeenCalled();
  });

  it('does not save a default: the project’s room is not kept once the filter is gone', () => {
    draw(undefined, vi.fn(), demoAgents, 'demo-api-tests');
    expect(localStorage.getItem('agora.shell.chat.last')).toBeNull();
  });

  it('on the room chosen last, over the project’s', () => {
    const go = draw(undefined);
    act(() => row('Everyone in api-tests')?.click());
    go.mockClear();
    draw(undefined, go);
    expect(go).toHaveBeenCalledTimes(1);
    expect(go).toHaveBeenCalledWith('chat', roomKey('demo-api-tests'), true);
  });

  it('stays on All messages once that was chosen by hand', () => {
    const go = draw(roomKey('demo-api-tests'));
    act(() => row('All messages')?.click());
    expect(go).toHaveBeenLastCalledWith('chat', undefined);
    go.mockClear();
    draw(undefined, go);
    expect(go).not.toHaveBeenCalled();
  });

  it('waits on All messages while the room chosen last is not known yet, then opens it', () => {
    const go = draw(undefined);
    act(() => row('Everyone in api-tests')?.click());
    go.mockClear();
    // Before the agents arrive (a reload) no room is known: nothing moves, not even to a room with unread.
    draw(undefined, go, []);
    expect(go).not.toHaveBeenCalled();
    draw(undefined, go);
    expect(go).toHaveBeenCalledWith('chat', roomKey('demo-api-tests'), true);
  });

  it('keeps the unread chip’s choice of an agent', () => {
    const go = draw('a4');
    expect(go).not.toHaveBeenCalled();
  });

});

describe('chatOpensOn', () => {
  const room = (id: string) => ({ key: roomKey(id), projectId: id, project: id, agents: [] });
  const rooms = [room('p1'), room('p2')];
  const base = { item: undefined, last: undefined, rooms, talks: [], projectId: undefined };
  it('keeps an item already chosen', () => expect(chatOpensOn({ ...base, item: 'x', last: roomKey('p1') })).toBeUndefined());
  it('1: the last choice, while it exists, over the project’s room', () => expect(chatOpensOn({ ...base, last: roomKey('p1'), projectId: 'p2' })).toBe(roomKey('p1')));
  it('1: All messages chosen by hand stays All messages', () => expect(chatOpensOn({ ...base, last: '', projectId: 'p2' })).toBeUndefined());
  it('1 gone → 2: a removed room falls through to the project’s room', () => expect(chatOpensOn({ ...base, last: roomKey('gone'), projectId: 'p2' })).toBe(roomKey('p2')));
  it('2: the project’s room', () => expect(chatOpensOn({ ...base, projectId: 'p2' })).toBe(roomKey('p2')));
  it('3: All messages', () => expect(chatOpensOn({ ...base })).toBeUndefined());
  it('3: a project without a room', () => expect(chatOpensOn({ ...base, projectId: 'p9' })).toBeUndefined());
});

describe('Team chat’s machine tags', () => {
  it('are left out in a room whose agents all work on one machine', () => {
    // api-tests: codex · teal on the build server only (its other agent is closed).
    draw(roomKey('demo-api-tests'));
    expect(host.querySelectorAll('main .chat-mailbox__row').length).toBeGreaterThan(0);
    expect(tags()).toEqual([]);
  });

  it('stay in a room across machines and in All messages', () => {
    draw(roomKey('demo-login'));
    expect(tags()).toContain('Windows PC');
    act(() => row('All messages')?.click());
    draw(undefined);
    expect(tags()).toEqual(expect.arrayContaining(['Laptop', 'Windows PC']));
  });
});
