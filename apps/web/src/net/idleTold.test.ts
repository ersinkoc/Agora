import { describe, expect, it } from 'vitest';
import type { AgentTileModel } from '../model';
import { IDLE_WAIT_MS, idleStep, NO_RESTS, UNREAD_WAIT_MS, type IdleBook } from './idleTold';

const agent = (over: Partial<AgentTileModel> = {}): AgentTileModel => ({ id: 'n/a', name: 'a', accent: '', machine: 'm', workspace: '', state: 'idle', preview: '', ...over });
const never = () => false;
const step = (book: IdleBook, list: AgentTileModel[], now: number, finished: string[] = [], seen: (a: AgentTileModel) => boolean = never) => idleStep(book, list, finished, now, seen);

describe('who is told of as finished and idle', () => {
  it.each(['idle', 'finished'] as const)('tells once, two minutes after it stopped (%s)', (state) => {
    const list = [agent({ state })];
    const a = step(NO_RESTS, list, 0, ['n/a']);
    expect(a).toMatchObject({ tell: [], nextAt: IDLE_WAIT_MS });
    expect(step(a.book, list, IDLE_WAIT_MS - 1).tell).toEqual([]);
    const b = step(a.book, list, IDLE_WAIT_MS);
    expect(b.tell).toEqual(['n/a']);
    expect(b.nextAt).toBeUndefined();
    expect(step(b.book, list, IDLE_WAIT_MS * 9).tell).toEqual([]);
    expect(step(step(b.book, list, IDLE_WAIT_MS * 10, ['n/a']).book, list, IDLE_WAIT_MS * 11).tell).toEqual(['n/a']); // it stopped again
  });

  it('says nothing of an agent it did not see stop', () => {
    expect(step(step(NO_RESTS, [agent()], 0).book, [agent()], IDLE_WAIT_MS * 5).tell).toEqual([]);
  });

  it.each([
    ['works again', { state: 'working' }], ['waits for the person', { state: 'needs-you' }], ['ended', { closed: true }],
    ['is on a machine that went away', { away: true }], ['is not known', { state: 'unknown' }],
  ] as [string, Partial<AgentTileModel>][])('forgets one that %s meanwhile', (_, over) => {
    const a = step(NO_RESTS, [agent()], 0, ['n/a']);
    const b = step(a.book, [agent(over)], 1000);
    expect(step(b.book, [agent()], IDLE_WAIT_MS * 2).tell).toEqual([]);
  });

  it('forgets one that left the list, a helper, and one the person looked at', () => {
    const a = step(NO_RESTS, [agent()], 0, ['n/a']);
    expect(step(step(a.book, [], 1).book, [agent()], IDLE_WAIT_MS).tell).toEqual([]);
    expect(step(a.book, [agent()], IDLE_WAIT_MS, [], () => true).tell).toEqual([]);
    const helper = agent({ parentId: 'n/b' });
    expect(step(step(NO_RESTS, [helper], 0, ['n/a']).book, [helper], IDLE_WAIT_MS).tell).toEqual([]);
  });

  it('takes a machine that comes back as it is', () => {
    const a = step(NO_RESTS, [agent({ state: 'working', away: true })], 0);
    const b = step(a.book, [agent()], 1000, ['n/a']);
    expect(step(b.book, [agent()], IDLE_WAIT_MS * 2).tell).toEqual([]);
  });

  it.each([
    ['a job of its own', [agent({ jobs: { running: 0, waiting: 1 } })]],
    ['a helper at work', [agent(), agent({ id: 'n/h', parentId: 'n/a', state: 'working' })]],
    ['an unread message', [agent({ unreadMessages: 1 })]],
  ] as [string, AgentTileModel[]][])('waits for %s, and two minutes more once it is over', (_, held) => {
    const a = step(NO_RESTS, held, 0, ['n/a']);
    const b = step(a.book, held, IDLE_WAIT_MS * 2);
    expect(b.tell).toEqual([]);
    const c = step(b.book, [agent()], IDLE_WAIT_MS * 3);
    expect(c).toMatchObject({ tell: [], nextAt: IDLE_WAIT_MS * 4 });
    expect(step(c.book, [agent()], IDLE_WAIT_MS * 4).tell).toEqual(['n/a']);
  });

  it('waits two minutes after a helper also when a message is still unread by then', () => {
    const helper = agent({ id: 'n/h', parentId: 'n/a', state: 'working' }), unread = agent({ unreadMessages: 1 });
    const a = step(NO_RESTS, [unread, helper], 0, ['n/a']);
    const over = UNREAD_WAIT_MS + 10_000;
    const b = step(a.book, [unread], over);
    expect(b).toMatchObject({ tell: [], nextAt: over + IDLE_WAIT_MS });
    expect(step(b.book, [unread], over + IDLE_WAIT_MS).tell).toEqual(['n/a']);
  });

  it('counts anew when the agent stopped again though this window did not see it work', () => {
    const a = step(NO_RESTS, [agent({ since: 1_000_000 })], 0, ['n/a']);
    const b = step(a.book, [agent({ since: 1_000_000 + IDLE_WAIT_MS })], IDLE_WAIT_MS);
    expect(b).toMatchObject({ tell: [], nextAt: IDLE_WAIT_MS * 2 });
  });

  it('a message nobody delivers holds it back for ten minutes only', () => {
    const list = [agent({ unreadMessages: 2 })];
    const a = step(NO_RESTS, list, 0, ['n/a']);
    expect(a.nextAt).toBe(UNREAD_WAIT_MS);
    expect(step(a.book, list, UNREAD_WAIT_MS - 1).tell).toEqual([]);
    expect(step(a.book, list, UNREAD_WAIT_MS).tell).toEqual(['n/a']);
  });
});
