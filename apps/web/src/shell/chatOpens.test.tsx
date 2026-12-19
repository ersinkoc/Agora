// @vitest-environment jsdom
// t-4421 (UI round 5, R5-4; the round 4 close audit's gap 6, frame `chat`): Team chat opens on the room chosen last in this browser,
// else on the first room with unread messages, else on All messages. All messages chosen by hand stays chosen; the unread chip's choice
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

const draw = (item: string | undefined, go = vi.fn(), fleet: readonly AgentTileModel[] = demoAgents) => {
  const state: PanelState = { fleet: [...fleet], machines: demoMachines as MachineModel[], approvals: [], attention: [], changed: [], messages: demoMessages, boards: [], projects: [], now: Date.now(), link: 'live' };
  const props: PlaceProps = { state, sources: {}, actions: { openAgent: () => {} } as unknown as HostActions, nav: { place: 'chat', item, go },
    host: { workspace: () => null, panel: () => null, agentList: () => null, heldMessages: demoMessages } };
  act(() => root.render(<Shell places={PLACES} props={props} start={null} end={null} onSide={() => {}} />));
  return go;
};
const row = (text: string) => [...host.querySelectorAll<HTMLElement>('aside.shell-side .shell-list > *')].find((r) => r.textContent?.includes(text));
const tags = () => [...host.querySelectorAll('main .chat-mailbox__machine')].map((x) => x.textContent ?? '');

describe('Team chat opens', () => {
  it('on the conversation that holds the unread messages when no room has any and none was chosen before', () => {
    const go = draw(undefined);
    // t-4476: wrongstack · rose's 2 unread are claude · amber's direct messages, so their conversation, never ui-polish's empty room.
    expect(go).toHaveBeenCalledWith('chat', talkKey('a1', 'a4'), true);
  });

  it('on the room chosen last, over one with unread', () => {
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

  it('on nothing new when no room has unread and none was chosen', () => {
    const go = draw(undefined, vi.fn(), demoAgents.map((a) => ({ ...a, unreadMessages: 0 })));
    expect(go.mock.calls).toEqual([]);
  });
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
