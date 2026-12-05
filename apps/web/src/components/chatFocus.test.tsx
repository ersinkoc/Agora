// @vitest-environment jsdom
// ADR-0147 Amendment A point 5 (t-2314): a click on an agent's unread chip in its pane header opens Team chat at the messages written to
// that agent (to it alone, or a channel post that reached it), under a line that names it and shows all again.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import { fromSnapshot, messageFor, recentMessages, type MessageModel } from '../net/view';
import { chatFocus, setChatFocus } from './chatFocus';
import { TeamChat } from './TeamChat';
import { UnreadChip } from './UnreadChip';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); setChatFocus(undefined); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); setChatFocus(undefined); });

const NOW = 1_800_000_000_000;
const msg = (body: string, over: Partial<MessageModel> = {}): MessageModel => ({ from: 'codex · teal', fromId: 'n/x', to: 'claude · plum', toId: 'n/p', body, atMs: NOW - 60_000, crossMachine: false, ...over });
const plum: AgentTileModel = { id: 'n/p', name: 'claude · plum', kind: 'claude', accent: 'var(--agent-plum)', machine: 'laptop', workspace: '/w', state: 'idle', preview: '', unreadMessages: 2 };
const bodies = () => [...host.querySelectorAll('.team-msg__body')].map((e) => e.textContent);

describe('the unread chip opens Team chat at the agent', () => {
  it('a folded channel post is for each agent it reached', () => {
    const posted = (pos: number, to: string) => ({ pos, event: { producerId: 'a', seq: pos, atMs: 1000 + pos, messagePosted: { messageId: `m-${pos}`, fromAgentId: 'x', to, body: '[#rm] hello all' } } });
    const v = fromSnapshot({ pos: 9, agents: [{ agentId: 'a/x', nodeId: 'a', kind: 'claude', running: true }], recentMessages: [posted(3, 'a/p'), posted(4, 'a/q')] });
    const [row] = recentMessages(v);
    expect(row?.to).toBe('#rm');
    expect([messageFor(row!, 'a/p'), messageFor(row!, 'a/q'), messageFor(row!, 'a/r')]).toEqual([true, true, false]);
    expect(messageFor(msg('one'), 'n/p')).toBe(true);
    expect(messageFor(msg('one'), 'n/x')).toBe(false); // what it wrote is not written to it
  });

  it('the pane header\'s chip is a button that asks for the agent\'s messages; the card\'s stays inside its card', () => {
    const asked: string[] = [];
    act(() => root.render(<><UnreadChip agent={plum} onOpen={() => asked.push(plum.id)} /><span id="card"><UnreadChip agent={plum} nested onOpen={() => asked.push('card')} /></span></>));
    const button = host.querySelector<HTMLButtonElement>('button[data-unread]');
    expect(button?.getAttribute('aria-label')).toBe('2 Team chat messages it has not read yet. Show them in Team chat');
    act(() => button?.click());
    expect(asked).toEqual(['n/p']);
    expect(host.querySelector('#card button')).toBeNull();
    expect(host.querySelector('#card [data-unread]')?.getAttribute('tabindex')).toBeNull();
  });

  it('shows only the messages written to the agent until the person shows all again', () => {
    const notices = [{ id: 'k1', channel: '#rm', project: 'demo', title: 'A task', atMs: NOW - 1_000 }];
    const messages = [msg('to plum'), msg('to another', { toId: 'n/q', to: 'gemini · rose' }), msg('posted to the room', { toId: undefined, to: '#rm', toIds: ['n/q', 'n/p'] })];
    act(() => root.render(<TeamChat messages={messages} notices={notices} fleet={[plum]} now={NOW} />));
    expect(bodies()).toEqual(['A task', 'to plum', 'to another', 'posted to the room']);
    act(() => setChatFocus('n/p'));
    expect(bodies()).toEqual(['to plum', 'posted to the room']);
    expect(host.querySelector('[data-chat-focus]')?.textContent).toContain('Messages to claude · plum');
    const all = [...host.querySelectorAll('button')].find((b) => b.textContent === 'All messages');
    act(() => all?.click());
    expect(chatFocus()).toBeUndefined();
    expect(bodies()).toEqual(['A task', 'to plum', 'to another', 'posted to the room']);
  });

  it('says so when the window holds none of them', () => {
    setChatFocus('n/p');
    act(() => root.render(<TeamChat messages={[msg('to another', { toId: 'n/q' })]} fleet={[plum]} now={NOW} />));
    expect(bodies()).toEqual([]);
    expect(host.textContent).toContain('No message to claude · plum among the ones this window holds.');
  });
});
