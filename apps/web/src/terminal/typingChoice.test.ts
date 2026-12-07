import { describe, expect, it } from 'vitest';
import { DEFAULT_TYPING_CHOICE, parseTypingChoice, readTypingChoice, saveTypingChoice, typingAsk } from './typingChoice';

const base = { scope: 'agent:a1', commands: ['terminal.input'], kind: 'typing' as const };
const places = { projectId: 'p-9', project: 'shop-api', machine: 'laptop' };

describe('the typing OK choice (t-3728)', () => {
  it('asks for this agent, an hour, typing only, by default', () => {
    expect(DEFAULT_TYPING_CHOICE).toEqual({ minutes: 60, scope: 'agent', messages: false });
    expect(typingAsk(base, DEFAULT_TYPING_CHOICE, places)).toEqual({ scope: 'agent:a1', commands: ['terminal.input'], kind: 'typing', ttlMs: 3_600_000 });
  });

  it('widens to the project or the machine, and adds messages', () => {
    expect(typingAsk(base, { minutes: 15, scope: 'project', messages: false }, places))
      .toEqual({ scope: 'project:p-9', commands: ['terminal.input'], kind: 'typing', ttlMs: 900_000 });
    expect(typingAsk(base, { minutes: 480, scope: 'machine', messages: true }, places))
      .toEqual({ scope: 'node', commands: ['terminal.input', 'agent.prompt'], kind: 'typing', ttlMs: 8 * 3_600_000 });
  });

  it('adds messages only to a wider grant: typing into this agent already covers sending it messages (ADR-0041 Amendment A)', () => {
    expect(typingAsk(base, { minutes: 60, scope: 'agent', messages: true }, places).commands).toEqual(['terminal.input']);
    expect(typingAsk(base, { minutes: 60, scope: 'project', messages: true }, places).commands).toEqual(['terminal.input', 'agent.prompt']);
  });

  it('falls back to this agent when the project or the machine is not known', () => {
    expect(typingAsk(base, { minutes: 240, scope: 'project', messages: false }, { machine: 'laptop' }).scope).toBe('agent:a1');
    expect(typingAsk(base, { minutes: 240, scope: 'machine', messages: false }, { projectId: 'p-9' }).scope).toBe('agent:a1');
  });

  it('keeps the last choice on this device and ignores anything it does not know', () => {
    const kv = new Map<string, string>();
    const store = { getItem: (k: string) => kv.get(k) ?? null, setItem: (k: string, v: string) => { kv.set(k, v); } };
    expect(readTypingChoice(store)).toEqual(DEFAULT_TYPING_CHOICE);
    saveTypingChoice({ minutes: 240, scope: 'machine', messages: true }, store);
    expect(readTypingChoice(store)).toEqual({ minutes: 240, scope: 'machine', messages: true });
    expect(parseTypingChoice('{"minutes":1440,"scope":"world","messages":"yes"}')).toEqual(DEFAULT_TYPING_CHOICE);
    expect(parseTypingChoice('not json')).toEqual(DEFAULT_TYPING_CHOICE);
    const broken = { getItem: () => { throw new Error('denied'); }, setItem: () => { throw new Error('full'); } };
    expect(readTypingChoice(broken)).toEqual(DEFAULT_TYPING_CHOICE);
    expect(() => saveTypingChoice(DEFAULT_TYPING_CHOICE, broken)).not.toThrow();
  });
});
