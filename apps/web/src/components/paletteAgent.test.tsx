import { describe, expect, it } from 'vitest';
import { paletteAgent } from './CommandPalette';

// t-10482: the palette's agent rows draw the kind the Agents list and Home draw, not the whole generated name.
describe("the palette's agent avatar", () => {
  it('keeps the agent ID so its own character applies in search too', () => {
    expect(paletteAgent({ id: 'n/a', accent: 'var(--agent-teal)', kind: 'codex', name: 'codex · teal' }).id).toBe('n/a');
  });
  it('takes the kind the node reported', () => {
    expect(paletteAgent({ accent: 'var(--agent-teal)', kind: 'codex', name: 'codex · teal' })).toEqual({ accent: 'var(--agent-teal)', kind: 'codex' });
  });

  it("takes the generated name's first part when no kind is reported, never the whole name", () => {
    expect(paletteAgent({ accent: 'var(--agent-sky)', name: 'claude · sky' }).kind).toBe('claude');
    expect(paletteAgent({ accent: 'var(--agent-rose)', name: 'codex · rose' }).kind).toBe('codex');
  });
});
