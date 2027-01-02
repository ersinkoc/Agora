// @vitest-environment jsdom
// t-19180: who comes back after a weekend reads on the phone's Home, under the requests, how many agents failed and how many messages wait.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import type { BoardModel, BoardTaskModel } from '../net/view';
import { BoardReviewContext } from '../components/BoardReview';
import { phoneBoardKey, takeOpenTask, useOpenTaskAsk } from '../components/boardQuery';
import { PhoneHome } from './Phone';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const machines = [{ id: 'n1', name: 'laptop', os: 'linux', online: true, agentsRunning: 1, lastSeenMs: 0 }];
const agent = (id: string, over: Partial<AgentTileModel> = {}): AgentTileModel =>
  ({ id: `n1/${id}`, name: `claude · ${id}`, accent: '', kind: 'claude', machine: 'laptop', machineId: 'n1', workspace: 'w', state: 'idle', preview: '', ...over });
const review = (id: string): BoardTaskModel => ({ id: `shop:${id}`, taskId: id, title: id, status: 'review', owner: 'codex · rose', review: { revision: 3, state: 'pending' } });
const board = (tasks: BoardTaskModel[]): BoardModel => ({ projectId: 'shop', project: 'shop', folders: [], leases: [], tasks });
const decides = { decide: vi.fn(async () => undefined), read: vi.fn(async () => undefined) } as unknown as NonNullable<Parameters<typeof BoardReviewContext.Provider>[0]['value']>;
let asked: string | undefined;
function Asked() { asked = useOpenTaskAsk(phoneBoardKey({ projectId: 'shop' }))?.task; return null; }
const draw = (agents: AgentTileModel[], boards: BoardModel[] = [], link: 'live' | 'offline' = 'live') => act(() => root.render(<BoardReviewContext.Provider value={decides}><Asked />
  <PhoneHome agents={agents} machines={machines} approvals={[]} boards={boards} link={link} onOpen={() => {}} /></BoardReviewContext.Provider>));
const waits = () => host.querySelector<HTMLAnchorElement>('[data-phone-home-reviews]');
const line = () => host.querySelector('[data-phone-fleet]')?.textContent;
const unread = () => host.querySelector<HTMLAnchorElement>('[data-phone-home-unread]');

it('says the failed agents in its line and the unread messages in a row that opens Team chat', () => {
  draw([agent('a', { unreadMessages: 14 }), agent('b', { state: 'finished', closed: true, exitCode: 1, unreadMessages: 3 }), agent('c', { state: 'finished', closed: true, exitCode: 0 })]);
  expect(line()).toBe('1 failed, 1 idle');
  expect(unread()?.textContent).toBe('14 unread messages');
  expect(unread()?.getAttribute('href')).toBe('#/messages');
});

it('says neither at zero', () => {
  draw([agent('a')]);
  expect(line()).toBe('1 idle');
  expect(unread()).toBeNull();
});

it('brings the first failed agent into view from its number', () => {
  const seen = vi.fn();
  Element.prototype.scrollIntoView = seen;
  draw([agent('a'), agent('b', { state: 'finished', closed: true, exitCode: 1 })]);
  act(() => host.querySelector<HTMLButtonElement>('[data-phone-show-failed]')!.click());
  expect(seen).toHaveBeenCalledOnce();
  expect(document.activeElement?.textContent).toContain('claude · b');
});

it('names the reports that wait and asks for the first one, and has no such row at none', () => {
  draw([agent('a')], [board([{ ...review('t-1'), status: 'open', review: undefined }])]);
  expect(waits()).toBeNull();
  draw([agent('a')], [board([review('t-7'), review('t-8')])]);
  expect(waits()?.textContent).toBe('2 reviews wait for you');
  expect(waits()?.getAttribute('href')).toBe('#/projects/shop/tasks');
  act(() => waits()!.click());
  expect(asked).toBe('shop:t-7');
  act(() => takeOpenTask());
});

it('leaves both rows out while the link is down, where the line says that it is old', () => {
  draw([agent('a', { unreadMessages: 2 }), agent('b', { state: 'finished', closed: true, exitCode: 1 })], [board([review('t-7')])], 'offline');
  expect(line()).toBe('Not connected, last known: 1 failed, 1 idle');
  expect(host.querySelector('[data-phone-show-failed]')).toBeNull();
  expect(unread()).toBeNull();
  expect(waits()).toBeNull();
});
