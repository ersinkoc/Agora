// @vitest-environment jsdom
// t-19180: who comes back after a weekend reads on the phone's Home, under the requests, how many agents failed and how many messages wait.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import type { BoardModel, BoardTaskModel } from '../net/view';
import { BoardReviewContext } from '../components/BoardReview';
import { PhoneHome, PhoneReview } from './Phone';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { vi.useRealTimers(); act(() => root.unmount()); host.remove(); });

const machines = [{ id: 'n1', name: 'laptop', os: 'linux', online: true, agentsRunning: 1, lastSeenMs: 0 }];
const agent = (id: string, over: Partial<AgentTileModel> = {}): AgentTileModel =>
  ({ id: `n1/${id}`, name: `claude · ${id}`, accent: '', kind: 'claude', machine: 'laptop', machineId: 'n1', workspace: 'w', state: 'idle', preview: '', ...over });
const review = (id: string): BoardTaskModel => ({ id: `shop:${id}`, taskId: id, title: id, status: 'review', owner: 'codex · rose', review: { revision: 3, state: 'pending' } });
const board = (tasks: BoardTaskModel[]): BoardModel => ({ projectId: 'shop', project: 'shop', folders: [], leases: [], tasks });
const decides = { decide: vi.fn(async () => undefined), read: vi.fn(async () => undefined) } as unknown as NonNullable<Parameters<typeof BoardReviewContext.Provider>[0]['value']>;
const draw = (agents: AgentTileModel[], boards: BoardModel[] = [], link: 'live' | 'offline' = 'live') => act(() => root.render(<BoardReviewContext.Provider value={decides}>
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

it('names the reports that wait and leads to the first one, and has no such row at none', () => {
  draw([agent('a')], [board([{ ...review('t-1'), status: 'open', review: undefined }])]);
  expect(waits()).toBeNull();
  draw([agent('a')], [board([review('t-7'), review('t-8')])]);
  expect(waits()?.textContent).toBe('2 reviews wait for you');
  expect(waits()?.getAttribute('href')).toBe('#/home/review/shop%3At-7');
});

it('leaves both rows out while the link is down, where the line says that it is old', () => {
  draw([agent('a', { unreadMessages: 2 }), agent('b', { state: 'finished', closed: true, exitCode: 1 })], [board([review('t-7')])], 'offline');
  expect(line()).toBe('Not connected, last known: 1 failed, 1 idle');
  expect(host.querySelector('[data-phone-show-failed]')).toBeNull();
  expect(unread()).toBeNull();
  expect(waits()).toBeNull();
});

const page = (boards: BoardModel[], link: 'live' | 'offline' = 'live') => act(() => root.render(<BoardReviewContext.Provider value={decides}>
  <PhoneReview id="shop:t-7" boards={boards} link={link} /></BoardReviewContext.Provider>));
const button = (name: string) => [...host.querySelectorAll('button')].find((b) => b.textContent === name);

it('opens the report on a page of its own, with both answers', async () => {
  vi.mocked(decides.read).mockResolvedValueOnce({ summary: 'Renamed in 4 files.', refs: [] });
  page([board([review('t-7')])]);
  expect(host.querySelector('h1')?.textContent).toBe('Review');
  expect(host.querySelector('[data-phone-review] h2')?.textContent).toBe('t-7');
  expect(host.querySelectorAll('.kit-tag')).toHaveLength(0); // the bar says Review once
  await act(async () => { button('Read report')!.click(); });
  expect(host.textContent).toContain('Renamed in 4 files.');
  expect(button('Return to Backlog')).toBeDefined();
  expect(button('Accept')).toBeDefined();
});

it('goes back to Home once the report is decided, and not while the link is down', () => {
  vi.useFakeTimers();
  window.location.hash = '#/home/review/shop%3At-7';
  page([], 'offline');
  expect(window.location.hash).toBe('#/home/review/shop%3At-7');
  page([board([review('t-7')])]);
  expect(window.location.hash).toBe('#/home/review/shop%3At-7');
  page([board([{ ...review('t-7'), status: 'done', review: undefined }])]);
  act(() => { vi.advanceTimersByTime(0); });
  expect(window.location.hash).toBe('#/');
});

it('goes Home at once from the address of a task decided elsewhere', () => {
  vi.useFakeTimers();
  window.location.hash = '#/home/review/shop%3At-7';
  page([board([{ ...review('t-7'), status: 'done', review: undefined }])]);
  act(() => { vi.advanceTimersByTime(0); });
  expect(window.location.hash).toBe('#/');
});

it('waits a little for a report opened by its address, as a large board can come after the snapshot', () => {
  vi.useFakeTimers();
  window.location.hash = '#/home/review/shop%3At-7';
  page([]);
  expect(host.querySelector('[role=status]')?.textContent).toBe('Reading task…');
  act(() => { vi.advanceTimersByTime(4000); });
  page([board([review('t-7')])]);
  act(() => { vi.advanceTimersByTime(10_000); });
  expect(window.location.hash).toBe('#/home/review/shop%3At-7');
  act(() => root.render(null));
  page([]);
  act(() => { vi.advanceTimersByTime(5000); });
  expect(window.location.hash).toBe('#/');
});
