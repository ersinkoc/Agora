import { describe, expect, it, vi } from 'vitest';
import { closeMirror, openMirror } from './desktopMirror';

const shell = (invoke: unknown) => ({ isTauri: true, __TAURI_INTERNALS__: { invoke } });

describe('the desktop app mirror of a preview (ADR-0194)', () => {
  it('asks the app for the mirror of a port with its ticket and takes its loopback port', async () => {
    const invoke = vi.fn(async () => 50001);
    expect(await openMirror(7451, 'T', shell(invoke))).toEqual({ ok: true, port: 50001 });
    expect(invoke).toHaveBeenCalledWith('preview_mirror_open', { port: 7451, ticket: 'T' });
  });
  it('says why not: the app\'s own code, an answer that is no port, or no app at all', async () => {
    expect(await openMirror(7451, 'T', shell(async () => { throw 'entry'; }))).toEqual({ ok: false, code: 'entry' });
    expect(await openMirror(7451, 'T', shell(async () => { throw new Error('x'); }))).toEqual({ ok: false, code: 'failed' });
    for (const answer of [0, 70000, 1.5, '5', undefined]) {
      expect(await openMirror(7451, 'T', shell(async () => answer))).toEqual({ ok: false, code: 'failed' });
    }
    expect(await openMirror(7451, 'T', {})).toEqual({ ok: false, code: 'refused' });
  });
  it('closes by its loopback port, and a refusal or no app is nothing to report', async () => {
    const invoke = vi.fn(async () => undefined);
    await closeMirror(50001, shell(invoke));
    expect(invoke).toHaveBeenCalledWith('preview_mirror_close', { port: 50001 });
    await expect(closeMirror(1, shell(async () => { throw 'refused'; }))).resolves.toBeUndefined();
    await expect(closeMirror(1, {})).resolves.toBeUndefined();
  });
});
