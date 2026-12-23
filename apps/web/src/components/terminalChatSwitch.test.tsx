// @vitest-environment jsdom
// ADR-0168 (t-5520 S3b): a terminal agent shown full size (the Focus page, the phone) switches between its Terminal and its Conversation
// where the window passes a conversation for it. It starts on its Terminal; the Conversation has a composer and says the state once (its
// session bar), so the header or the title bar leaves it out. ADR-0186 also accepts a terminal history source.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { AgentTileModel } from '../model';
import type { ChatSource } from '../net/chat';
import type { TerminalSource } from '../terminal/source';
import { Focus } from '../pages/Focus';
import { PhoneAgent } from '../phone/Phone';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
(globalThis as { ResizeObserver?: unknown }).ResizeObserver = class { observe() {} unobserve() {} disconnect() {} };
vi.mock('../terminal/TerminalView', () => ({ TerminalView: () => <div data-terminal-stub="" /> }));

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const agent: AgentTileModel = { id: 'n1/a1', name: 'claude · amber', accent: '', machine: 'laptop', machineId: 'n1', workspace: 'w', state: 'working', preview: '', tokens: 215 };
const machines = [{ id: 'n1', name: 'laptop', os: 'linux', online: true, agentsRunning: 1, lastSeenMs: 0 }];
const chat: ChatSource = { connect: () => ({ close() {} }) };
const send = async () => true;
const switchOf = () => host.querySelector('[data-terminal-chat-switch]');
const choose = (view: 'terminal' | 'chat') => act(() => { host.querySelector<HTMLButtonElement>(`[data-terminal-chat-switch] [data-view="${view}"]`)?.click(); });
const pressed = () => host.querySelector('[data-terminal-chat-switch] [aria-pressed="true"]')?.getAttribute('data-view');

describe('a terminal agent full size, with a conversation (ADR-0168)', () => {
  it('switches on the Focus page, and the header leaves the state to the session bar', async () => {
    await act(async () => root.render(<Focus agent={agent} chatSource={chat} sendPrompt={send} onBack={() => {}} />));
    expect(switchOf()?.textContent).toContain(t('chat-log'));
    expect(pressed()).toBe('terminal');
    expect(host.querySelector('header')?.innerHTML).toContain('state state--working');
    choose('chat');
    expect(pressed()).toBe('chat');
    expect(host.querySelector('[aria-label="Conversation"] textarea')).not.toBeNull();
    expect(host.querySelector('header')?.innerHTML).not.toContain('state state--working');
    expect(host.querySelector('header')?.textContent).not.toContain('215 tokens used');
    choose('terminal');
    expect(host.querySelector('textarea')).toBeNull();
  });

  // t-11614 slice 2 (M6): the phone draws no chat bar, so the top bar says the state in either view (before, t-5434 left a conversation's to that bar).
  it('switches on the phone, and the title bar says the state in either view', async () => {
    const title = () => host.querySelector('.phone-title')?.parentElement?.querySelector('.kit-pill');
    await act(async () => root.render(<PhoneAgent agent={agent} agents={[agent]} machines={machines} approvals={[]} chatSource={chat} sendPrompt={send} onOpen={() => {}} onBack={() => {}} />));
    expect(pressed()).toBe('terminal');
    expect(title()).not.toBeNull();
    choose('chat');
    expect(host.querySelector('.phone-pane textarea')).not.toBeNull();
    expect(title()).not.toBeNull();
    expect(host.querySelector('[data-chat-header]')).toBeNull();
  });

  it('keeps the phone\'s tools to one row beside the switch: changes and files as labelled icon buttons', async () => {
    const tools = () => host.querySelector('.phone-tools');
    const props = { agents: [agent], machines, approvals: [], loadDiff: async () => ({}) as never, filesOf: () => ({}) as never, onOpen: () => {}, onBack: () => {} };
    const busy = { ...agent, filesChanged: 2 };
    await act(async () => root.render(<PhoneAgent {...props} agent={busy} agents={[busy]} chatSource={chat} />));
    expect(tools()?.classList.contains('phone-tools--compact')).toBe(true);
    const icons = [...host.querySelectorAll<HTMLButtonElement>('.phone-tools .phone-tools__icon')];
    expect(icons.map((b) => [b.getAttribute('aria-label'), b.textContent])).toEqual([[t('changes-files', { count: 2 }), '2'], [t('console-files'), '']]);
    // Without a conversation the row is as before: the words on the buttons.
    await act(async () => root.render(<PhoneAgent {...props} agent={busy} agents={[busy]} />));
    expect(tools()?.classList.contains('phone-tools--compact')).toBe(false);
    expect(tools()?.textContent).toContain(t('changes-files', { count: 2 }));
  });

  it('uses a read-only history on Focus and phone without a session reader', async () => {
    const source = { connect: () => ({ close() {}, sendInput() {}, resize() {} }) };
    await act(async () => root.render(<Focus agent={agent} source={source} onBack={() => {}} />));
    choose('chat');
    expect(host.querySelector('[data-terminal-history]')).not.toBeNull();
    choose('terminal');
    expect(host.querySelector('[data-terminal-stub]')).not.toBeNull();
    await act(async () => root.render(<PhoneAgent agent={agent} agents={[agent]} machines={machines} approvals={[]} source={source} onOpen={() => {}} onBack={() => {}} />));
    choose('chat');
    expect(host.querySelector('[data-terminal-history]')).not.toBeNull();
    expect(host.querySelector('textarea')).toBeNull();
  });

  it('has no switch without a conversation, nor for a closed agent', async () => {
    await act(async () => root.render(<Focus agent={agent} onBack={() => {}} />));
    expect(switchOf()).toBeNull();
    await act(async () => root.render(<Focus agent={{ ...agent, closed: true }} chatSource={chat} onBack={() => {}} />));
    expect(switchOf()).toBeNull();
    await act(async () => root.render(<PhoneAgent agent={agent} agents={[agent]} machines={machines} approvals={[]} onOpen={() => {}} onBack={() => {}} />));
    expect(switchOf()).toBeNull();
  });
});

it.each([
  { phone: false, terminal: false }, { phone: true, terminal: false },
  { phone: false, terminal: true }, { phone: true, terminal: true },
])('hides the download in an open history when disconnected (phone=$phone, terminal=$terminal)', async ({ phone, terminal }) => {
  const tile = { ...agent, terminal };
  const older = vi.fn(async () => ({
    lines: [{ id: 1, atMs: 1, role: 'agent' as const, kind: 'text' as const, text: 'saved', path: '' }], more: false,
  }));
  const props = { agent: tile, chatSource: { ...chat, older }, sendPrompt: send, onBack: () => {} };
  const show = (offline: boolean) => act(async () => root.render(phone
    ? <PhoneAgent {...props} agents={[tile]} machines={machines} approvals={[]} onOpen={() => {}} link={offline ? 'offline' : 'live'} />
    : <Focus {...props} stale={offline} />));
  await show(false);
  if (terminal) choose('chat');
  // The phone opens History from the agent's ⋯ menu (M6); the other frames from the chat bar's button.
  if (phone) {
    await act(async () => host.querySelector<HTMLButtonElement>('button[aria-haspopup=menu][aria-label^="Actions for"]')!.click());
    await act(async () => [...document.querySelectorAll<HTMLElement>('[role=menuitem]')].find((e) => e.textContent === t('chat-browse'))!.click());
  } else await act(async () => host.querySelector<HTMLButtonElement>(`button[aria-label="${t('chat-browse')}"]`)!.click());
  const dialog = () => document.querySelector('[role=dialog]')?.textContent;
  expect(dialog()).toContain(t('chat-md-download'));
  await show(true);
  expect(dialog()).toContain(t('chat-browse'));
  expect(dialog()).not.toContain(t('chat-md-download'));
  expect(older).toHaveBeenCalledTimes(1);
});

it('keeps already read lines in Focus when a terminal ends and its machine goes away and back', () => {
  const connect = vi.fn<TerminalSource['connect']>((receive, options) => {
    if (options?.historyLines) receive({ type: 'snapshot', bytes: new Uint8Array(), history: new TextEncoder().encode('KEPT SUNFLOWER 308') });
    return { close() {}, sendInput() {}, resize() {} };
  });
  const source = { connect };
  const show = (closed: boolean, away = false) => act(() => root.render(
    <Focus agent={{ ...agent, terminal: true, closed }} source={source} machineAway={away} onBack={() => {}} />,
  ));
  show(false);
  choose('chat');
  const rows = () => host.querySelector('[data-terminal-history] pre')?.textContent;
  expect(rows()).toBe('KEPT SUNFLOWER 308');
  connect.mockClear();
  for (const away of [false, true, false]) {
    show(true, away);
    expect(rows()).toBe('KEPT SUNFLOWER 308');
    expect(switchOf()).toBeNull();
    expect(host.querySelector('textarea')).toBeNull();
    expect(host.textContent).toContain('The last output may be missing.');
    expect(host.querySelector<HTMLButtonElement>('[data-terminal-history] button')?.disabled).toBe(true);
  }
  expect(connect).not.toHaveBeenCalled();
  show(false);
  expect(connect).toHaveBeenCalledOnce();
  expect(host.textContent).toContain(t('terminal-past-limit'));
  expect(host.querySelector<HTMLButtonElement>('[data-terminal-history] button')?.disabled).toBe(false);
});
