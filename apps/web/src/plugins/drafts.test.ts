// Prepared prompts wait for their agent's message box (ADR-0114 Amendment B, B5): the person's draft is never touched, and a text waits
// only briefly.
import { describe, expect, it } from 'vitest';
import { DRAFT_WAIT_MS, draftStore } from './drafts';

describe('the draft store', () => {
  it('a box that holds text, or text still waiting, makes the agent busy; an empty box does not', () => {
    let now = 0;
    const s = draftStore(() => now);
    let text = '';
    const off = s.register('a1', () => text);
    expect(s.holdsText('a1')).toBe(false);
    text = '  ';
    expect(s.holdsText('a1')).toBe(false);
    text = 'mine';
    expect(s.holdsText('a1')).toBe(true);
    expect(s.holdsText('a2')).toBe(false);
    off();
    expect(s.holdsText('a1')).toBe(false);
    s.put('a2', 'from a plugin', { name: 'P', dev: false });
    expect(s.holdsText('a2')).toBe(true);
    now += DRAFT_WAIT_MS + 1;
    expect(s.holdsText('a2')).toBe(false);
  });
  it('a waiting text is taken once, tells its listeners, and is gone once it waited too long', () => {
    let now = 0;
    const s = draftStore(() => now);
    let told = 0;
    const off = s.subscribe(() => { told++; });
    s.put('a1', 'hello', { name: 'P', dev: true });
    expect(told).toBe(1);
    expect(s.take('a1')).toMatchObject({ agent: 'a1', text: 'hello', plugin: { name: 'P', dev: true } });
    expect(s.take('a1')).toBeUndefined();
    s.put('a1', 'late', { name: 'P', dev: false });
    now += DRAFT_WAIT_MS + 1;
    expect(s.take('a1')).toBeUndefined();
    off();
    s.put('a1', 'x', { name: 'P', dev: false });
    expect(told).toBe(2);
  });
});
