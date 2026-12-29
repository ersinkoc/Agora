import { beforeEach, describe, expect, it } from 'vitest';
import { AGENT_LOOKS_KEY, MAX_AGENT_LOOK_BYTES, agentChoiceOf, agentLooksAreNewer, agentLooksSnapshot, agentLooksWriteIssue, forgetAgentLook, readAgentLooks, resetAgentLooks, setAgentChoice } from './agentLooks';
import type { AgentChoice } from '../characters/choiceIds';

const kv = () => {
  const data = new Map<string, string>();
  return { data, getItem: (key: string) => data.get(key) ?? null, setItem: (key: string, value: string) => { data.set(key, value); }, removeItem: (key: string) => { data.delete(key); } };
};
beforeEach(() => resetAgentLooks());

describe('browser-only personal agent looks', () => {
  it('applies only closed choices and retains safe future IDs without rendering them', () => {
    const parsed = readAgentLooks(JSON.stringify({ v: 1, looks: {
      'n/a': { id: 'character:visor', at: 10 },
      'n/future': { id: 'character:future-drawing', at: 20, extra: 7 },
      'n/url': { id: 'https://example.invalid/icon.svg', at: 30 },
      'n/markup': { id: '<svg onload="bad()"/>', at: 40 },
      'n/bad-time': { id: 'character:pilot', at: Infinity },
    } }));
    expect([...parsed.looks.keys()]).toEqual(['n/a', 'n/future']);
    const store = kv(); store.setItem(AGENT_LOOKS_KEY, JSON.stringify({ v: 1, extra: 'kept', looks: Object.fromEntries(parsed.looks) }));
    expect(setAgentChoice('n/b', 'emoji:pilot', store, 50)).toBe(true);
    expect(agentChoiceOf('n/future')).toBeUndefined();
    expect(JSON.parse(store.getItem(AGENT_LOOKS_KEY)!)).toMatchObject({ extra: 'kept', looks: { 'n/future': { id: 'character:future-drawing', at: 20, extra: 7 } } });
  });

  it.each(['snail', 'mushroom', 'balloon', 'sailboat', 'crab', 'whale', 'cat', 'acorn', 'cloud', 'sock', 'cactus', 'lantern'] as const)('reads a saved %s character without expanding the emoji choices', id => {
    const store = kv();
    store.setItem(AGENT_LOOKS_KEY, JSON.stringify({ v: 1, looks: { 'n/kept': { id: `character:${id}`, at: 100 } } }));
    expect(setAgentChoice('n/other', 'character:visor', store, 110)).toBe(true);
    expect(agentChoiceOf('n/kept')).toBe(`character:${id}`);
    expect(setAgentChoice('n/emoji', `emoji:${id}` as AgentChoice, store, 120)).toBe(false);
    expect(agentChoiceOf('n/kept')).toBe(`character:${id}`);
  });

  it('separates two agents of the same kind and keeps a timestamped reset', () => {
    const store = kv();
    setAgentChoice('n/a', 'character:visor', store, 100);
    setAgentChoice('n/b', 'emoji:pilot', store, 110);
    expect(agentChoiceOf('n/a')).toBe('character:visor');
    expect(agentChoiceOf('n/b')).toBe('emoji:pilot');
    setAgentChoice('n/a', '', store, 200);
    expect(agentChoiceOf('n/a')).toBeUndefined();
    expect(agentLooksSnapshot().get('n/a')).toEqual({ id: '', at: 200 });
    expect(agentChoiceOf('n/b')).toBe('emoji:pilot');
    resetAgentLooks();
    setAgentChoice('n/c', 'character:kind', store, 300);
    expect(agentChoiceOf('n/a')).toBeUndefined();
    expect(agentChoiceOf('n/b')).toBe('emoji:pilot');
  });

  it('merges a newer other-tab clearing before writing and keeps the stored value on ties', () => {
    const store = kv();
    setAgentChoice('n/a', 'character:visor', store, 100);
    store.setItem(AGENT_LOOKS_KEY, JSON.stringify({ v: 1, looks: { 'n/a': { id: '', at: 200 } } }));
    setAgentChoice('n/b', 'emoji:pilot', store, 300);
    expect(agentLooksSnapshot().get('n/a')).toEqual({ id: '', at: 200 });
    store.setItem(AGENT_LOOKS_KEY, JSON.stringify({ v: 1, looks: { 'n/b': { id: 'emoji:visor', at: 300 } } }));
    setAgentChoice('n/c', 'character:kind', store, 400);
    expect(agentChoiceOf('n/b')).toBe('emoji:visor');
  });

  it('never overwrites a newer format or accepts a caller-supplied asset URL', () => {
    const store = kv(), text = JSON.stringify({ v: 2, looks: { 'n/a': { id: 'character:visor', at: 100 } } });
    store.setItem(AGENT_LOOKS_KEY, text);
    expect(setAgentChoice('n/a', 'character:pilot', store, 200)).toBe(false);
    expect(agentLooksAreNewer()).toBe(true);
    expect(store.getItem(AGENT_LOOKS_KEY)).toBe(text);
    resetAgentLooks();
    expect(setAgentChoice('n/a', 'https://example.invalid/a.svg' as AgentChoice, store, 300)).toBe(false);
  });

  it('bounds cache entries including removal marks, with deterministic tie order', () => {
    const looks = Object.fromEntries(Array.from({ length: 501 }, (_, i) => [`n/${i}`, { id: i % 2 ? '' : 'character:visor', at: i }]));
    const parsed = readAgentLooks(JSON.stringify({ v: 1, looks }));
    expect(parsed.looks.size).toBe(500);
    expect(parsed.looks.has('n/0')).toBe(false);
    expect(parsed.looks.get('n/499')?.id).toBe('');
    expect(readAgentLooks('{oops').looks.size).toBe(0);
  });

  it('rejects a choice trimmed after a clock rollback instead of reporting a false save', () => {
    const store = kv();
    const text = JSON.stringify({ v: 1, looks: Object.fromEntries(Array.from({ length: 500 }, (_, i) => [`n/${i}`, { id: 'character:visor', at: 100 }])) });
    store.setItem(AGENT_LOOKS_KEY, text);
    expect(setAgentChoice('n/z', 'character:watering-can', store, 99)).toBe(false);
    expect(agentLooksWriteIssue()).toBe('unavailable');
    expect(agentLooksSnapshot().size).toBe(500);
    expect(agentChoiceOf('n/z')).toBeUndefined();
    expect(store.getItem(AGENT_LOOKS_KEY)).toBe(text);
  });

  it('protects an oversized newer payload without overwriting or applying it', () => {
    const store = kv(), text = JSON.stringify({ v: 2, looks: {}, future: 'x'.repeat(MAX_AGENT_LOOK_BYTES) });
    store.setItem(AGENT_LOOKS_KEY, text);
    expect(readAgentLooks(text).issue).toBe('too-large');
    expect(setAgentChoice('n/a', 'character:visor', store, 100)).toBe(false);
    expect(agentLooksWriteIssue()).toBe('too-large');
    expect(store.getItem(AGENT_LOOKS_KEY)).toBe(text);
    expect(agentLooksSnapshot().size).toBe(0);
  });

  it('rejects a write crossing the UTF-8 byte limit while preserving previous memory and bytes', () => {
    const store = kv();
    const prefix = { v: 1, looks: { 'n/kept': { id: 'emoji:pilot', at: 10 } }, extra: '' };
    const text = JSON.stringify({ ...prefix, extra: 'x'.repeat(MAX_AGENT_LOOK_BYTES - JSON.stringify(prefix).length - 4) });
    store.setItem(AGENT_LOOKS_KEY, text);
    expect(setAgentChoice('n/new', 'character:watering-can', store, 100)).toBe(false);
    expect(agentChoiceOf('n/kept')).toBe('emoji:pilot');
    expect(agentChoiceOf('n/new')).toBeUndefined();
    expect(agentLooksWriteIssue()).toBe('too-large');
    expect(store.getItem(AGENT_LOOKS_KEY)).toBe(text);
    expect(readAgentLooks(JSON.stringify({ v: 1, looks: {}, extra: '🙂'.repeat(MAX_AGENT_LOOK_BYTES / 3) })).issue).toBe('too-large');
  });

  it('holds for this visit when storage is denied, and forgetting clears the override', () => {
    const denied = { getItem() { throw Error('denied'); }, setItem() { throw Error('denied'); }, removeItem() { throw Error('denied'); } };
    expect(setAgentChoice('n/a', 'character:watering-can', denied, 100)).toBe(true);
    expect(agentChoiceOf('n/a')).toBe('character:watering-can');
    forgetAgentLook('n/a');
    expect(agentChoiceOf('n/a')).toBeUndefined();
    expect(agentLooksSnapshot().get('n/a')?.id).toBe('');
  });
});
