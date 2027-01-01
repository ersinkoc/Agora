import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterAll, describe, expect, it } from 'vitest';
import { frameLoader, LOADER, lightLoader } from './frameLoader';

const source = readFileSync(new URL('./public/plugin-frame.js', import.meta.url), 'utf8');
// The file the build leaves, made by the very hook it runs on the copy of `public/`.
const dir = mkdtempSync(join(tmpdir(), 'frame-loader-'));
writeFileSync(join(dir, LOADER), source);
(frameLoader().writeBundle as (options: { dir: string }) => void)({ dir });
const built = readFileSync(join(dir, LOADER), 'utf8');
afterAll(() => rmSync(dir, { recursive: true, force: true }));

type Handler = (event: Record<string, unknown>) => void;
/** A frame that is only what the loader touches: it keeps, in order, all the loader does to the world outside it. */
function frame(code: string, { origin = 'null', framed = true } = {}) {
  const did: unknown[] = [];
  const on = new Map<string, Handler[]>();
  const host = { postMessage: (m: unknown, to: string) => did.push(['post', structuredClone(m), to]) };
  const win: Record<string, unknown> = { RTCPeerConnection: 1, webkitRTCPeerConnection: 2, mozRTCIceCandidate: 3, RTC: 4, other: 5 };
  win.parent = framed ? host : win;
  class KeyboardEvent { }
  for (const name of ['code', 'altKey', 'shiftKey', 'ctrlKey', 'metaKey']) Object.defineProperty(KeyboardEvent.prototype, name, { configurable: true, get(this: Record<string, unknown>) { return this[`_${name}`]; } });
  const element = (tag: string) => { const at = new Map<string, () => void>(); return { tag, addEventListener: (n: string, f: () => void) => at.set(n, f), fire: (n: string) => at.get(n)?.() } as Record<string, unknown> & { fire(n: string): void }; };
  const scripts: (Record<string, unknown> & { fire(n: string): void })[] = [];
  const document = { documentElement: { style: {} as Record<string, string>, lang: '', dir: '' }, createElement: element,
    head: { appendChild: (e: (typeof scripts)[number]) => { scripts.push(e); did.push(['append', e.tag, e.src ?? e.textContent]); } } };
  let urls = 0, now = 0;
  new Function('window', 'self', 'document', 'addEventListener', 'KeyboardEvent', 'URL', 'Blob', 'TextDecoder', 'performance', code)(
    win, { origin }, document, (n: string, f: Handler, capture?: boolean) => { did.push(['listens', n, !!capture]); on.set(n, [...(on.get(n) ?? []), f]); }, KeyboardEvent,
    { createObjectURL: (b: { type: string }) => `blob:${++urls}:${b.type}` }, class { type: string; constructor(_: unknown, o: { type: string }) { this.type = o.type; } }, TextDecoder, { now: () => now });
  const message = (data: unknown, from: unknown = host) => on.get('message')?.forEach((f) => f({ source: from, data }));
  return { did, win, document, scripts, message, later: (ms: number) => { now += ms; },
    key: (keys: Record<string, unknown>, isTrusted: unknown = true) => on.get('keydown')?.forEach((f) => f(Object.assign(new KeyboardEvent() as Record<string, unknown>, { isTrusted }, Object.fromEntries(Object.entries(keys).map(([k, v]) => [`_${k}`, v]))))) };
}
const bytes = (s: string) => new TextEncoder().encode(s);
const load = (more: Record<string, unknown> = {}) => ({ agora: 1, type: 'load', entry: 'panel.js', panel: 'main', scheme: 'light', lang: 'tr', dir: 'rtl', granted: ['agents.read'],
  plugin: { id: 'p', name: 'P', version: '1', secret: 'x' }, files: [{ name: 'panel.js', type: 'text/javascript', bytes: bytes('1') }, { name: 'a.css', type: 'text/css', bytes: bytes('b{}') }, { name: 'i.png', type: 'image/png', bytes: bytes('i') }], ...more });
type Api = Record<string, (...a: never[]) => unknown> & Record<string, unknown>;

/** One long visit: every message, call and key the border answers or refuses. Returns all that was seen. */
async function visit(code: string): Promise<unknown[]> {
  const f = frame(code), seen: unknown[] = [];
  const stranger = { postMessage() { /* not the window */ } };
  for (const [data, from] of [[load(), stranger], [load(), null], [{ ...load(), agora: 2 }], [{ ...load(), agora: '1' }], [null], ['load'], [{ agora: 1, type: 'nothing' }]] as const) { if (from === undefined) f.message(data); else f.message(data, from); }
  seen.push(['before load', 'agora' in f.win, f.did.length]);
  f.message(load());
  const api = f.win.agora as Api;
  seen.push(Object.keys(api).sort(), Object.isFrozen(api), api.plugin, api.granted, Object.isFrozen(api.granted), api.scheme, api.panel, api.version, f.document.documentElement);
  seen.push(Object.getOwnPropertyDescriptor(f.win, 'agora')?.writable, Object.getOwnPropertyDescriptor(f.win, 'agora')?.configurable);
  // A second load, as a plugin might ask for, changes nothing.
  f.message(load({ granted: ['everything'], plugin: { id: 'q', name: 'Q', version: '2' } }));
  seen.push(f.win.agora === api, api.granted);
  const call = (name: string, ...args: unknown[]) => { const id = f.did.length; let out: unknown; try { out = (api[name] as (...a: unknown[]) => unknown)(...args); } catch (e) { out = `threw ${String(e)}`; }
    if (out instanceof Promise) out.then((v) => seen.push([name, id, 'ok', v]), (e: Error) => seen.push([name, id, 'no', e.message])); else seen.push([name, typeof out === 'function' ? 'a function' : out]); return out; };
  const long = (n: number) => 'x'.repeat(n);
  call('read', 'agents.read'); call('read', 'boards.read');
  const got: unknown[] = [];
  const stop = call('watch', 'agents.read', (d: unknown) => got.push(['data', d]), (e: Error) => got.push(['error', e.message])) as () => void;
  call('watch', 'chat.read', (d: unknown) => got.push(['data2', d]));
  for (const a of [['p'], ['p', 'a'], [long(41)], ['p', long(129)], [1], ['p', 1]]) call('open', ...a);
  for (const a of [['a'], [long(129)], [null]]) call('focus', ...a);
  for (const a of [['a', 't'], ['a', long(4097)], [long(129), 't'], ['a', 1]]) call('prepare', ...a);
  for (const a of [['s'], [null], [long(33)], [1], ['s', { icon: 'i', tone: 'ok' }], ['s', { icon: 1 }], ['s', { icon: long(33) }], ['s', { tone: 1 }], ['s', { tone: long(33) }]]) call('status', ...a);
  for (const a of [['n'], [null], [long(121)], ['n', { icon: 'i', tone: 'ignored' }]]) call('notice', ...a);
  for (const a of [['i.png'], ['i.png'], ['panel.js'], ['none']]) call('file', ...a);
  const ids = (f.did as [string, { id?: number }][]).filter(([what, m]) => what === 'post' && m.id).map(([, m]) => m.id as number);
  f.message({ agora: 1, type: 'result', id: ids[0], ok: true, data: { n: 1 } }, stranger);
  f.message({ agora: 1, type: 'result', id: ids[0], ok: true, data: { n: 2 } });
  f.message({ agora: 1, type: 'result', id: ids[1], ok: false, error: 'not-granted' });
  f.message({ agora: 1, type: 'result', id: ids[2], ok: true, data: 'first' });
  f.message({ agora: 1, type: 'update', id: ids[2], data: 'again' }); f.message({ agora: 1, type: 'update', id: ids[2], data: 'forged' }, stranger);
  f.message({ agora: 1, type: 'result', id: ids[3], ok: false, error: 'unavailable' }); f.message({ agora: 1, type: 'update', id: ids[3], data: 'late' });
  stop(); stop(); f.message({ agora: 1, type: 'update', id: ids[2], data: 'after stop' });
  for (const id of ids.slice(4)) f.message({ agora: 1, type: 'result', id, ok: id % 2 === 0, data: id, error: `e${id}` });
  // A link that came before the plugin listens waits for it while it starts, for five seconds.
  f.message({ agora: 1, type: 'link', text: 'early', pattern_id: 'l' }); f.message({ agora: 1, type: 'command', command: 'lost' });
  call('onLink', (...a: unknown[]) => got.push(['link', ...a])); call('onCommand', (...a: unknown[]) => got.push(['command', ...a]));
  f.message({ agora: 1, type: 'link', text: 'now', pattern_id: 'l' }); f.message({ agora: 1, type: 'link', text: 1, pattern_id: 'l' }); f.message({ agora: 1, type: 'link', text: 'x', pattern_id: 'l' }, stranger);
  f.message({ agora: 1, type: 'command', command: 'go' }); f.message({ agora: 1, type: 'command', command: 1 }); f.message({ agora: 1, type: 'command', command: 'go' }, stranger);
  call('onLink', 1); f.message({ agora: 1, type: 'link', text: 'kept', pattern_id: 'l' }); f.later(5001); call('onLink', (...a: unknown[]) => got.push(['link2', ...a]));
  call('onLink', null); f.scripts.find((s) => s.tag === 'script')?.fire('load'); f.message({ agora: 1, type: 'link', text: 'dropped', pattern_id: 'l' }); call('onLink', (...a: unknown[]) => got.push(['link3', ...a]));
  const safe = { code: 'KeyS', altKey: true, shiftKey: true, ctrlKey: true, metaKey: false };
  f.key(safe); f.key(safe, false); f.key(safe, 1); f.key({ ...safe, ctrlKey: false, metaKey: true }); f.key({ ...safe, ctrlKey: false }); f.key({ ...safe, shiftKey: false }); f.key({ ...safe, altKey: false }); f.key({ ...safe, code: 'KeyA' });
  await new Promise((r) => setTimeout(r, 0));
  return [f.did, seen, got, Object.fromEntries(Object.entries(f.win).filter(([k]) => k !== 'agora' && k !== 'parent')), f.win.RTCPeerConnection, Object.getOwnPropertyDescriptor(f.win, 'mozRTCIceCandidate')];
}

describe('the built loader of a plugin\'s frame', () => {
  it('has lost its comments and white space, and not one name or check', () => {
    expect(built.length).toBeLessThan(source.length * 0.6);
    for (const check of ["self.origin!==`null`||window.parent===window)return", 'e.source!==host)return', 'm.agora!==1)return', 'e.isTrusted===true', 'if(!loaded){loaded=true;start(m)}']) expect(built).toContain(check);
    const words = (code: string) => code.match(/[A-Za-z_$][\w$]*/g) ?? [];
    const kept = new Set(words(built));
    expect(words(source.replace(/^\s*\/\/.*$/gm, '').replace('/* already fixed */', '')).filter((word) => !kept.has(word))).toEqual([]);
  });

  it('answers and refuses every message, call and key as its source does', async () => {
    const [from, to] = [await visit(source), await visit(built)];
    expect(to).toEqual(from);
    const posts = (from[0] as [string, { type?: string }][]).filter(([what]) => what === 'post').map(([, m]) => m.type);
    expect(posts[0]).toBe('boot');
    expect(posts.filter((t) => t === 'safe-key')).toHaveLength(2);
    expect(from[2]).toEqual([['data', 'first'], ['data', 'again'], ['link', 'early', 'l'], ['link', 'now', 'l'], ['command', 'go']]);
    expect(from[1]).toContainEqual(['before load', false, 3]);
  });

  // The comparison above is worth what it notices: each check of the border taken out of the source is seen by it.
  it.each([['who sent it', 'if (e.source !== host) return;', ''], ['the mark of a message', ' || m.agora !== 1', ''], ['one load only', 'if (!loaded) {', 'if (true) {'], ['a key the person pressed', 'e.isTrusted === true && ', ''],
    ['a length', 'if (agentId.length > 128 || text.length > 4096)', 'if (false)'], ['the five seconds of a link', 'performance.now() < linkExpires', 'true'], ['the end of WebRTC', 'writable: false, configurable: false', 'writable: true, configurable: true']])('notices the loss of %s', async (_, check, without) => {
    expect(source).toContain(check);
    expect(await visit(source.replace(check, without)).catch(() => 'broken')).not.toEqual(await visit(source));
  });

  it.each([['outside a frame', { framed: false }], ['in a frame with an origin of its own', { origin: 'https://agora.example' }]])('does nothing %s', (_, where) => {
    for (const code of [source, built]) {
      const f = frame(code, where);
      f.message(load());
      expect(f.did).toEqual([]);
      expect('agora' in f.win).toBe(false);
      expect(f.win.RTCPeerConnection).toBeUndefined();
    }
  });

  it('stops the build when the loader cannot be read, or is not in the build', () => {
    expect(() => lightLoader('(function () { if (')).toThrow(/frame-loader/);
    expect(() => (frameLoader().writeBundle as (options: { dir: string }) => void)({ dir: join(dir, 'nowhere') })).toThrow();
  });
});
  it('still runs in strict mode, so that no callback of a plugin can walk back into it', () => {
    // A directive only in plain quotes: in backticks, which the build writes for other strings, it would say nothing.
    expect(built).toMatch(/^\(function\(\)\{"use strict";/);
  });

