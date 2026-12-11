import { describe, expect, it } from 'vitest';
import { offersTranscript, TRANSCRIPT_CAPABILITY } from './transcriptView';

describe('offersTranscript', () => {
  const caps = (list: readonly string[]) => (node: string) => (node === 'm1' ? list : undefined);
  const reads = (node: string, kind: string) => node === 'm1' && kind === 'claude-code';
  const agent = { machineId: 'm1', kind: 'claude-code', closed: false };

  it('is offered for a live terminal agent whose machine reads its kind\'s session file', () => {
    expect(offersTranscript(agent, caps([TRANSCRIPT_CAPABILITY]), reads)).toBe(true);
  });

  it('is not offered without the capability, for another kind, a closed agent, a chat agent or an unknown machine', () => {
    expect(offersTranscript(agent, caps([]), reads)).toBe(false);
    expect(offersTranscript({ ...agent, kind: 'codex' }, caps([TRANSCRIPT_CAPABILITY]), reads)).toBe(false);
    expect(offersTranscript({ ...agent, closed: true }, caps([TRANSCRIPT_CAPABILITY]), reads)).toBe(false);
    expect(offersTranscript({ ...agent, terminal: false }, caps([TRANSCRIPT_CAPABILITY]), reads)).toBe(false);
    expect(offersTranscript({ ...agent, machineId: 'm2' }, caps([TRANSCRIPT_CAPABILITY]), reads)).toBe(false);
    expect(offersTranscript({ ...agent, machineId: undefined }, caps([TRANSCRIPT_CAPABILITY]), reads)).toBe(false);
  });

  it('asks about the Shell\'s kind for an agent started by hand inside a Shell', () => {
    expect(offersTranscript({ ...agent, kind: 'claude-code', hostKind: 'shell' }, caps([TRANSCRIPT_CAPABILITY]), reads)).toBe(false);
  });
});
