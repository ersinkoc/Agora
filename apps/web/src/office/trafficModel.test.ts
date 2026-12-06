import { describe, expect, it } from 'vitest';
import type { MessageModel } from '../net/view';
import type { OfficeChange } from './changes';
import { officeMessageKey } from './model';
import { messageWhere, trafficKeys, unseenCount } from './trafficModel';

const message = (over: Partial<MessageModel> = {}): MessageModel => ({
  from: 'codex · dusk', to: 'claude · mint', body: 'ready', atMs: 1_000, crossMachine: false, fromId: 'm1/a', toId: 'm1/b', ...over,
});
const change = (key: string): OfficeChange => ({ key, kind: 'state', atMs: 2_000, agentId: 'm1/a', state: 'working' });

describe('messageWhere', () => {
  it('says the one machine a message stayed in', () => {
    expect(messageWhere(message(), 'laptop', 'laptop')).toEqual({ key: 'office-route-in', machine: 'laptop' });
  });
  it('says the machines a message went between, in its direction', () => {
    expect(messageWhere(message(), 'laptop', 'Studio')).toEqual({ key: 'office-route-between', from: 'laptop', to: 'Studio' });
    expect(messageWhere(message(), 'Studio', 'laptop')).toEqual({ key: 'office-route-between', from: 'Studio', to: 'laptop' });
  });
  it('says a channel post is one, whatever machines are known', () => {
    expect(messageWhere(message({ to: '#review' }), 'laptop', undefined)).toEqual({ key: 'office-route-channel' });
    expect(messageWhere(message({ to: '#review' }))).toEqual({ key: 'office-route-channel' });
  });
  it('guesses nothing when a machine is unknown', () => {
    expect(messageWhere(message(), 'laptop', undefined)).toBeUndefined();
    expect(messageWhere(message(), undefined, 'laptop')).toBeUndefined();
    expect(messageWhere(message(), '', '')).toBeUndefined();
  });
});

describe('the Traffic badge', () => {
  const messages = [message(), message({ atMs: 3_000, body: 'done' })];
  const changes = [change('state:m1/a:1'), change('state:m1/b:2')];

  it('keys every message and change once, a change never mistaken for a message', () => {
    const keys = trafficKeys(messages, changes);
    expect(keys).toHaveLength(4);
    expect(new Set(keys).size).toBe(4);
    expect(keys).toContain(officeMessageKey(message()));
    expect(keys).toContain('change:state:m1/a:1');
  });

  it('counts only what arrived since the pane was last open, and 0 right after it was', () => {
    const before = trafficKeys(messages.slice(0, 1), changes.slice(0, 1));
    const seen = new Set(before);
    expect(unseenCount(before, seen)).toBe(0);
    // One message and one change arrive while the pane is closed: the badge says 2, not the 4 listed.
    expect(unseenCount(trafficKeys(messages, changes), seen)).toBe(2);
    // Opening the pane sees everything listed: back to 0.
    const now = trafficKeys(messages, changes);
    expect(unseenCount(now, new Set(now))).toBe(0);
  });

  it('never counts an item twice, nor one that left the list', () => {
    expect(unseenCount(['a', 'a', 'b'], new Set())).toBe(2);
    expect(unseenCount(['b'], new Set(['a']))).toBe(1);
    expect(unseenCount([], new Set(['a']))).toBe(0);
  });
});
