// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel, UiState } from '../model';
import { attentionList } from '../net/fleet';
import { attentionPrefs } from '../net/attention';
import { idleLine } from '../net/idleLine';
import { IDLE_WAIT_MS } from '../net/idleTold';
import { onScreen } from '../net/onScreen';
import { soundPrefs } from '../net/sounds';
import type { BoardModel } from '../net/view';
import { AgentAlerts, type PagePresence } from './AgentAlerts';
import { IDLE_LINE_MS, IdleNotice } from './IdleNotice';
import { IDLE_GAP_MS, LINK_SETTLE_MS } from './useIdleTold';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const agent = (id: string, state: UiState, over: Partial<AgentTileModel> = {}): AgentTileModel =>
  ({ id, name: `agent-${id}`, accent: '', machine: 'laptop', workspace: 'w', state, preview: '', ...over });
let host: HTMLElement, root: Root, page: PagePresence, list: AgentTileModel[], more: { trusted?: boolean; boards?: BoardModel[] };
const onOpen = vi.fn(), onAll = vi.fn(), sent: { title: string; body?: string; tag?: string; n: { onclick?: () => void } }[] = [];
const owner = Symbol('test');
const line = () => document.querySelector<HTMLElement>('[data-idle-notice]');
const words = () => line()?.querySelector('.updated-notice__text')?.textContent?.replace(/[⁨⁩]/g, '');
const draw = (next: AgentTileModel[] = list, over = more) => {
  list = next; more = over;
  act(() => root.render(<><AgentAlerts agents={list} attention={attentionList([], list)} ready page={() => page} play={() => {}} inApp={false} safe={false} onOpen={onOpen} onAll={onAll} {...more} />
    <IdleNotice agents={list} onOpen={onOpen} onAll={onAll} /></>));
};
const pass = (ms: number) => act(() => { vi.advanceTimersByTime(ms); });
const stand = (visible: boolean, focused = visible) => {
  page = { visible, focused };
  vi.spyOn(document, 'visibilityState', 'get').mockReturnValue(visible ? 'visible' : 'hidden');
  vi.spyOn(document, 'hasFocus').mockReturnValue(focused);
  act(() => { window.dispatchEvent(new Event(focused ? 'focus' : 'blur')); });
};
// The window knows the fleet for a while, then the agents stop.
const start = (...ids: string[]) => { draw(ids.map((id) => agent(id, 'working'))); pass(LINK_SETTLE_MS); };
const rest = (...ids: string[]) => draw(list.map((a) => (ids.includes(a.id) ? { ...a, state: 'idle' } : a)));

beforeEach(() => {
  vi.useFakeTimers();
  setLanguage('en');
  localStorage.clear();
  soundPrefs.reset();
  attentionPrefs.setNotify('off');
  onOpen.mockClear(); onAll.mockClear(); sent.length = 0; more = {};
  class FakeNotification { static permission = 'granted'; onclick?: () => void; constructor(title: string, o: { body?: string; tag?: string }) { sent.push({ title, ...o, n: this }); } close() { /* nothing */ } }
  vi.stubGlobal('Notification', FakeNotification);
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
  stand(true);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  onScreen.withdraw(owner);
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  vi.useRealTimers();
});

describe('the line that an agent finished and is idle', () => {
  it('comes two minutes after the agent stopped, takes no focus, and goes by itself', () => {
    start('5');
    rest('5');
    pass(IDLE_WAIT_MS - 1);
    expect(line()).toBeNull();
    const before = document.activeElement;
    pass(1);
    expect(words()).toBe('agent-5 has finished and is idle');
    expect(line()!.getAttribute('role')).toBe('status');
    expect(document.activeElement).toBe(before);
    pass(IDLE_LINE_MS);
    expect(line()).toBeNull();
    pass(IDLE_WAIT_MS * 5);
    expect(line()).toBeNull();
  });

  it('says the same in Turkish', () => {
    setLanguage('tr');
    start('5'); rest('5'); pass(IDLE_WAIT_MS);
    expect(words()).toBe('agent-5 işini bitirdi ve boşta');
  });

  it('names the one card the agent held while it worked, also when it completed it before it stopped', () => {
    const board = (status: string) => [{ id: 'b', tasks: [{ taskId: 't-17923', title: 'x', status, ownerId: '5' }] }] as unknown as BoardModel[];
    draw([agent('5', 'working')], { boards: board('claimed') });
    pass(LINK_SETTLE_MS);
    draw(list, { boards: board('done') });
    rest('5'); pass(IDLE_WAIT_MS);
    expect(words()).toBe('agent-5 has finished and is idle (t-17923)');
  });

  it('is one line for several, joined while it is on screen, and at most one new line a minute', () => {
    start('1', '2', '3', '4');
    rest('1', '2'); pass(1000); rest('3');
    pass(IDLE_WAIT_MS - 1000);
    expect(words()).toBe('2 agents are idle');
    pass(1000);
    expect(words()).toBe('3 agents are idle');
    expect(document.querySelectorAll('[data-idle-notice]')).toHaveLength(1);
    rest('4');
    // Closed: a fourth, due within the minute, waits for its end.
    pass(IDLE_LINE_MS);
    expect(line()).toBeNull();
    pass(IDLE_WAIT_MS);
    expect(words()).toBe('agent-4 has finished and is idle');
  });

  it('waits for the end of the minute since the last one', () => {
    start('1', '2');
    rest('1'); pass(20_000); rest('2');
    pass(IDLE_WAIT_MS - 20_000);
    expect(words()).toBe('agent-1 has finished and is idle');
    pass(IDLE_GAP_MS - 1);
    expect(line()).toBeNull();
    pass(1);
    expect(words()).toBe('agent-2 has finished and is idle');
  });

  it.each([['a message', { unreadMessages: 1 }], ['a helper at work', undefined]] as const)('asks again before it says one that waited for the minute: %s came', (_, over) => {
    start('1', '2');
    rest('1'); pass(20_000); rest('2');
    pass(IDLE_WAIT_MS - 20_000);
    expect(words()).toBe('agent-1 has finished and is idle');
    pass(30_000); // agent-2 is due by now
    const before = list;
    draw(over ? list.map((a) => (a.id === '2' ? { ...a, ...over } : a)) : [...list, agent('h', 'working', { parentId: '2' })]);
    pass(IDLE_GAP_MS);
    expect(line()).toBeNull();
    draw(before);
    pass(IDLE_WAIT_MS - 1);
    expect(line()).toBeNull();
    pass(1);
    expect(words()).toBe('agent-2 has finished and is idle');
  });

  it('keeps the card of one that waits for the minute', () => {
    const boards = [{ id: 'b', tasks: [{ taskId: 't-7', title: 'x', status: 'claimed', ownerId: '2' }] }] as unknown as BoardModel[];
    draw([agent('1', 'working'), agent('2', 'working')], { boards });
    pass(LINK_SETTLE_MS);
    rest('1'); pass(20_000); rest('2');
    pass(IDLE_WAIT_MS - 20_000);
    pass(IDLE_LINE_MS);
    pass(IDLE_GAP_MS - IDLE_LINE_MS);
    expect(words()).toBe('agent-2 has finished and is idle (t-7)');
  });

  it('does not say what was due while the computer slept before it knows the fleet again', () => {
    start('1'); rest('1');
    act(() => { vi.setSystemTime(Date.now() + 3_600_000); vi.advanceTimersByTime(IDLE_WAIT_MS); });
    expect(line()).toBeNull();
    draw([agent('1', 'working')]);
    pass(LINK_SETTLE_MS * 2);
    expect(line()).toBeNull();
  });

  it('opens the one agent, or the place where several are seen', () => {
    start('1', '2');
    rest('1'); pass(IDLE_WAIT_MS);
    act(() => line()!.querySelector<HTMLButtonElement>('.button')!.click());
    expect(onOpen).toHaveBeenCalledWith('1');
    expect(line()).toBeNull();
    act(() => idleLine.add([{ agent: '1' }]));
    rest('2');
    act(() => idleLine.add([{ agent: '2' }]));
    act(() => line()!.querySelector<HTMLButtonElement>('.button')!.click());
    expect(onAll).toHaveBeenCalledTimes(1);
  });

  it('stays while the pointer is on it, and goes when its agent works again', () => {
    start('1'); rest('1'); pass(IDLE_WAIT_MS);
    act(() => { line()!.dispatchEvent(new MouseEvent('pointerover', { bubbles: true })); });
    pass(IDLE_LINE_MS * 3);
    expect(line()).not.toBeNull();
    draw([agent('1', 'working')]);
    expect(line()).toBeNull();
  });

  it('says nothing when the choice is off, or for an agent the person looks at', () => {
    soundPrefs.set({ finished: false });
    start('1'); rest('1'); pass(IDLE_WAIT_MS * 2);
    expect(line()).toBeNull();
    soundPrefs.set({ finished: true });
    draw([agent('1', 'working')]); rest('1');
    act(() => onScreen.publish(owner, { visible: new Set(['1']) }));
    pass(1000);
    act(() => onScreen.withdraw(owner));
    pass(IDLE_WAIT_MS * 2);
    expect(line()).toBeNull();
  });

  it('takes what it sees at a reload and after a lost link as it is, and keeps what it saw stop before', () => {
    draw([agent('1', 'idle')]); pass(IDLE_WAIT_MS * 2);
    expect(line()).toBeNull();
    start('1', '2');
    rest('1');
    draw(list, { trusted: false }); rest('2');
    draw(list, { trusted: true });
    const said: string[] = [];
    const off = idleLine.subscribe(() => said.push(...idleLine.get().map((e) => e.agent)));
    pass(IDLE_WAIT_MS * 4);
    off();
    expect(said).toEqual(['1']);
  });
});

describe('while the window is in the background', () => {
  it('a notification says it once, with its own tag, and a click opens the agent', () => {
    attentionPrefs.setNotify('generic');
    start('5'); stand(false); rest('5'); pass(IDLE_WAIT_MS);
    expect(sent).toMatchObject([{ title: 'Finished', body: 'An agent has finished and is idle', tag: 'agora-idle' }]);
    act(() => sent[0]!.n.onclick!());
    expect(onOpen).toHaveBeenCalledWith('5');
    stand(true); pass(IDLE_WAIT_MS);
    expect(line()).toBeNull();
    expect(sent).toHaveLength(1);
  });

  it('names the agent only when the person chose names', () => {
    attentionPrefs.setNotify('named');
    start('5'); stand(false); rest('5'); pass(IDLE_WAIT_MS);
    expect(sent[0]!.body!.replace(/[⁨⁩]/g, '')).toBe('agent-5 on laptop has finished and is idle');
  });

  it('without notifications the line waits until the person is back', () => {
    start('5'); stand(false); rest('5'); pass(IDLE_WAIT_MS * 4);
    expect(sent).toEqual([]);
    stand(true);
    expect(words()).toBe('agent-5 has finished and is idle');
    pass(IDLE_LINE_MS);
    expect(line()).toBeNull();
  });
});
