// t-11708: the kinds' `[paste]` answer is read once per machine, and again only after a failed read.
import { afterEach, describe, expect, it, vi } from 'vitest';
import { PASTE_KINDS_RETRY_MS, pasteKinds } from './pasteKinds';

afterEach(() => pasteKinds.reset());
const flush = () => new Promise((r) => setTimeout(r, 0));

describe('pasteKinds', () => {
  it('reads a machine once and answers by kind; a kind it does not list is none', async () => {
    const command = vi.fn(async () => ({ agentKinds: { kinds: [{ kind: 'claude-code', pasteImage: 'path', pasteImagePrefix: '' }, { kind: 'wrongstack', pasteImage: 'none' }] } }));
    expect(pasteKinds.of('n1', 'claude-code')).toBeUndefined();
    const v = pasteKinds.version();
    pasteKinds.load('n1', command as never);
    pasteKinds.load('n1', command as never);
    await flush();
    expect(command).toHaveBeenCalledTimes(1);
    expect(command).toHaveBeenCalledWith('n1', { agentKinds: {} });
    expect(pasteKinds.version()).toBeGreaterThan(v);
    expect(pasteKinds.of('n1', 'claude-code')).toEqual({ image: 'path', prefix: '' });
    expect(pasteKinds.of('n1', 'wrongstack')).toEqual({ image: 'none', prefix: '' });
    expect(pasteKinds.of('n1', 'other')).toEqual({ image: '', prefix: '' });
    pasteKinds.load('n1', command as never);
    expect(command).toHaveBeenCalledTimes(1);
  });

  it('reads again after a failed read, but not more than once a minute', async () => {
    const command = vi.fn().mockRejectedValueOnce(new Error('away')).mockResolvedValueOnce({ agentKinds: { kinds: [{ kind: 'codex', pasteImage: 'path' }] } });
    pasteKinds.load('n2', command as never, 1000);
    await flush();
    expect(pasteKinds.of('n2', 'codex')).toBeUndefined();
    pasteKinds.load('n2', command as never, 1000 + PASTE_KINDS_RETRY_MS - 1);
    expect(command).toHaveBeenCalledTimes(1);
    pasteKinds.load('n2', command as never, 1000 + PASTE_KINDS_RETRY_MS);
    await flush();
    expect(command).toHaveBeenCalledTimes(2);
    expect(pasteKinds.of('n2', 'codex')).toEqual({ image: 'path', prefix: '' });
  });

  it('forgets a machine that went away, so it is read again when it is back (perhaps updated)', async () => {
    const command = vi.fn(async () => ({ agentKinds: { kinds: [{ kind: 'codex', pasteImage: 'path' }] } }));
    pasteKinds.load('n3', command as never);
    await flush();
    pasteKinds.forget('n3');
    expect(pasteKinds.of('n3', 'codex')).toBeUndefined();
    pasteKinds.load('n3', command as never);
    await flush();
    expect(command).toHaveBeenCalledTimes(2);
    // An answer that arrives after the machine went away is dropped.
    let answer: (v: unknown) => void = () => {};
    const slow = vi.fn(() => new Promise((r) => { answer = r; }));
    pasteKinds.load('n4', slow as never);
    pasteKinds.forget('n4');
    answer({ agentKinds: { kinds: [{ kind: 'codex', pasteImage: 'path' }] } });
    await flush();
    expect(pasteKinds.of('n4', 'codex')).toBeUndefined();
  });
});
