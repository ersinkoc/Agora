import { describe, expect, it } from 'vitest';
import { forgetSigned, signRecorded, signedAs, signedHere } from './signedHere';

// t-5452: only a grant this device signed itself, exactly as it signed it, is signed again with one press (Extend, the restore card).

const NOW = 1_000_000;
function memory() {
  const m = new Map<string, string>();
  return { getItem: (k: string) => m.get(k) ?? null, setItem: (k: string, v: string) => { m.set(k, v); }, m };
}
const signed = { grantId: 'g1', scope: 'agent:a-1', commands: ['terminal.input'], expiresAtMs: NOW + 60 * 60_000, signerDeviceId: 'web-me' };
const listed = { machine: 'n1', signer: 'web-me', scope: 'agent:a-1', commands: ['terminal.input'], expiresAtMs: NOW + 60 * 60_000 };

describe('what this device signed (t-5452)', () => {
  it('records what was signed, and a listed grant counts only when it is that grant: never another machine, signer, reach, commands or end', async () => {
    const s = memory();
    expect(signedHere(listed, s)).toBe(false);
    expect(await signRecorded('n1', async () => signed, NOW, s)).toBe(signed);
    expect(signedHere(listed, s)).toBe(true);
    // As the machine lists it: the typing class spelled out (ADR-0041 Amendment A), in any order.
    expect(signedHere({ ...listed, commands: ['task.dispatch', 'terminal.input', 'agent.attach', 'agent.prompt'] }, s)).toBe(true);
    // What is signed again is what this device signed, never the listed spelling (agent-205's F1).
    expect(signedAs({ ...listed, commands: ['task.dispatch', 'terminal.input', 'agent.attach', 'agent.prompt'] }, s)).toEqual(['terminal.input']);
    expect(signedAs({ ...listed, machine: 'n2' }, s)).toBeUndefined();
    expect(signedHere({ ...listed, machine: 'n2' }, s)).toBe(false);
    expect(signedHere({ ...listed, signer: 'web-other' }, s)).toBe(false);
    expect(signedHere({ ...listed, signer: '' }, s)).toBe(false);
    expect(signedHere({ ...listed, scope: 'node' }, s)).toBe(false);
    expect(signedHere({ ...listed, scope: 'project:p-9' }, s)).toBe(false);
    expect(signedHere({ ...listed, commands: ['terminal.input', 'agent.prompt'] }, s)).toBe(false);
    expect(signedHere({ ...listed, commands: ['terminal.input', 'agent.prompt', 'task.dispatch', 'agent.attach', 'files.write'] }, s)).toBe(false);
    expect(signedHere({ ...listed, commands: ['terminal.*'] }, s)).toBe(false);
    expect(signedHere({ ...listed, commands: [] }, s)).toBe(false);
    expect(signedHere({ ...listed, expiresAtMs: listed.expiresAtMs + 1 }, s)).toBe(false);
  });

  it('a grant without a signer is nobody\'s, even one recorded so', async () => {
    const s = memory();
    await signRecorded('n1', async () => ({ ...signed, signerDeviceId: '' }), NOW, s);
    expect(signedHere({ ...listed, signer: '' }, s)).toBe(false);
  });

  it('a grant that was not signed records nothing', async () => {
    const s = memory();
    await expect(signRecorded('n1', async () => { throw new Error('no key'); }, NOW, s)).rejects.toThrow('no key');
    expect(s.m.size).toBe(0);
  });

  it('forgets a grant this window ended, keeps the others, and drops records whose grant has ended', async () => {
    const s = memory();
    await signRecorded('n1', async () => signed, NOW, s);
    await signRecorded('n1', async () => ({ ...signed, grantId: 'g2', scope: 'project:p-9' }), NOW, s);
    forgetSigned('n2', 'g1', s);
    expect(signedHere(listed, s)).toBe(true);
    forgetSigned('n1', 'g1', s);
    expect(signedHere(listed, s)).toBe(false);
    expect(signedHere({ ...listed, scope: 'project:p-9' }, s)).toBe(true);
    // A later signature drops the records whose grant has ended.
    await signRecorded('n1', async () => ({ ...signed, grantId: 'g3' }), NOW + 61 * 60_000, s);
    expect(signedHere({ ...listed, scope: 'project:p-9' }, s)).toBe(false);
  });

  it('a corrupt, foreign or unreadable store counts nothing as signed here', () => {
    for (const raw of ['{', '{"m":"n1"}', '[{"m":"n1","d":"web-me","s":"agent:a-1","c":["terminal.input"],"e":"1"}]', '[null,7]']) {
      const s = memory();
      s.m.set('agora.typing.signed.v1', raw);
      expect(signedHere(listed, s)).toBe(false);
    }
    expect(signedHere(listed, { getItem: () => { throw new Error('blocked'); } })).toBe(false);
    expect(signedHere(listed, undefined)).toBe(false);
  });

  it('a full store still signs, and offers nothing again', async () => {
    const s = { getItem: () => null, setItem: () => { throw new Error('QuotaExceededError'); } };
    expect(await signRecorded('n1', async () => signed, NOW, s)).toBe(signed);
    expect(signedHere(listed, s)).toBe(false);
  });
});
