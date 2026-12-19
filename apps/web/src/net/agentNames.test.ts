// A person's own agent names: a set refreshes its timestamp even when the word is unchanged.
import { describe, expect, it } from 'vitest';
import { MAX_AGENT_KEY, agentNamesSnapshot, parseAgentNames, resetAgentNames, setAgentName } from './agentNames';
import { mergeNames } from './agentNamesSync';

function memory() {
  const m = new Map<string, string>();
  return {
    getItem: (k: string) => m.get(k) ?? null,
    setItem: (k: string, v: string) => { m.set(k, v); },
    removeItem: (k: string) => { m.delete(k); },
  };
}

describe('setting an agent name again', () => {
  it('control: a changed name updates its timestamp', () => {
    resetAgentNames();
    const kv = memory();
    setAgentName('n/a', 'First', kv, 100);
    setAgentName('n/a', 'Second', kv, 200);
    expect(agentNamesSnapshot().get('n/a')).toEqual({ name: 'Second', at: 200 });
    resetAgentNames();
  });

  it('a repeated unchanged name outranks a name another device wrote between the sets', () => {
    resetAgentNames();
    const kv = memory();
    setAgentName('n/a', 'Same', kv, 100);
    setAgentName('n/a', 'Same', kv, 200);
    const local = agentNamesSnapshot();
    expect(local.get('n/a')).toEqual({ name: 'Same', at: 200 });
    const merged = mergeNames(local, { names: new Map([['n/a', { name: 'Remote', at: 175 }]]) });
    expect(merged.get('n/a')).toEqual({ name: 'Same', at: 200 });
    resetAgentNames();
  });

  it('a repeated clear outranks a name another device wrote between the clears', () => {
    resetAgentNames();
    const kv = memory();
    setAgentName('n/a', 'Name', kv, 100);
    setAgentName('n/a', '', kv, 150);
    setAgentName('n/a', '', kv, 200);
    const local = agentNamesSnapshot();
    expect(local.get('n/a')).toEqual({ name: '', at: 200 });
    const merged = mergeNames(local, { names: new Map([['n/a', { name: 'Remote', at: 175 }]]) });
    expect(merged.get('n/a')).toEqual({ name: '', at: 200 });
    resetAgentNames();
  });
});

describe('the longest key', () => {
  it('reads back a name kept under a 64 + 1 + 256 character key and drops a longer one', () => {
    const key = 'n'.repeat(64) + '/' + 'a'.repeat(256);
    expect(key.length).toBe(MAX_AGENT_KEY);
    const raw = JSON.stringify({ v: 1, names: { [key]: { name: 'Kept', at: 5 }, [key + 'b']: { name: 'Dropped', at: 5 } } });
    expect([...parseAgentNames(raw)]).toEqual([[key, { name: 'Kept', at: 5 }]]);
  });
});
