import { describe, expect, it, vi } from 'vitest';
import { endOwnSession, endSession, listSessions, readCode, readSignInInfo, readToken, setPassword, signIn, signInFromLink, signInInfo } from './session';

function store() {
  const m = new Map<string, string>();
  return { getItem: (k: string) => m.get(k) ?? null, setItem: (k: string, v: string) => void m.set(k, v) };
}

describe('hub token', () => {
  it('is taken from the fragment, kept, and removed from the address', () => {
    const s = store();
    expect(readToken('#token=ab%2Bc&/agent/x', s)).toEqual({ token: 'ab+c', rest: '#/agent/x' });
    expect(readToken('#/agent/x', s)).toEqual({ token: 'ab+c', rest: '#/agent/x' }); // later loads use the saved one
  });
  it('is absent when nothing was given', () => {
    expect(readToken('', store())).toEqual({ token: undefined, rest: '' });
  });
  it('ignores malformed escaping without overwriting the saved token', () => {
    const s = store();
    s.setItem('agora.hubToken', 'saved');
    for (const value of ['%', '%2', '%GG', '%E0%A4%A', '%ED%A0%80', '%FF']) {
      const hash = `#token=${value}&/agent/x`;
      expect(readToken(hash, s)).toEqual({ token: 'saved', rest: hash });
      expect(s.getItem('agora.hubToken')).toBe('saved');
      expect(readToken(hash, undefined)).toEqual({ token: undefined, rest: hash });
    }
    expect(readToken('#token=', s)).toEqual({ token: 'saved', rest: '#token=' });
    expect(readToken('#token=ab%2Bc&/agent/x', s)).toEqual({ token: 'ab+c', rest: '#/agent/x' });
  });
});

describe('sign-in', () => {
  const reply = (status: number, body?: unknown) => (async () => new Response(body === undefined ? '' : JSON.stringify(body), { status })) as unknown as typeof fetch;
  it('reads a code from the fragment', () => {
    expect(readCode('#code=AB12-CD34&/agent/x')).toEqual({ code: 'AB12-CD34', rest: '#/agent/x' });
    expect(readCode('#/x')).toEqual({ rest: '#/x' });
  });
  it('ignores invalid code escaping and keeps valid encoded codes', () => {
    for (const value of ['%', '%2', '%GG', '%E0%A4%A', '%ED%A0%80', '%FF']) {
      const hash = `#code=${value}&/agent/x`;
      expect(readCode(hash)).toEqual({ rest: hash });
    }
    expect(readCode('#code=')).toEqual({ rest: '#code=' });
    expect(readCode('#code=AB12%2DCD34&/agent/x')).toEqual({ code: 'AB12-CD34', rest: '#/agent/x' });
  });
  it('maps the hub answers', async () => {
    expect(await signIn('x', undefined, reply(401))).toEqual({ ok: false, reason: 'refused' });
    expect(await signIn('x', undefined, reply(429))).toEqual({ ok: false, reason: 'too-many' });
    expect(await signIn('x', undefined, reply(503))).toEqual({ ok: false, reason: 'busy' });
    expect(await signIn('x', undefined, reply(500))).toEqual({ ok: false, reason: 'failed' });
    expect(await signIn('x', undefined, reply(200, {}))).toEqual({ ok: false, reason: 'failed' });
    expect(await signIn('x', undefined, (async () => { throw new Error('offline'); }) as unknown as typeof fetch)).toEqual({ ok: false, reason: 'failed' });
  });
});

describe('screen password', () => {
  const calls: { url: string; init?: RequestInit }[] = [];
  const reply = (status: number, body?: unknown) => (async (url: string, init?: RequestInit) => {
    calls.push({ url, init });
    return new Response(body === undefined ? '' : JSON.stringify(body), { status });
  }) as unknown as typeof fetch;

  it('sends the password with the code only when one was typed', async () => {
    calls.length = 0;
    await signIn(' AB12-CD34 ', 'open sesame', reply(200, { token: 't' }));
    await signIn('AB12-CD34', undefined, reply(200, { token: 't' }));
    expect(JSON.parse(calls[0]!.init!.body as string)).toEqual({ code: 'AB12-CD34', password: 'open sesame' });
    expect(JSON.parse(calls[1]!.init!.body as string)).toEqual({ code: 'AB12-CD34' });
  });

  it('learns from the hub whether a password is needed, and an older hub needs none', async () => {
    expect(await signInInfo(reply(200, { passwordRequired: true, passwordSet: true }))).toEqual({ passwordRequired: true, passwordSet: true });
    expect(await signInInfo(reply(404))).toEqual({ passwordRequired: false, passwordSet: false });
    expect(await signInInfo((async () => new Response('<html>', { status: 200 })) as unknown as typeof fetch)).toEqual({ passwordRequired: false, passwordSet: false });
    // Without an answer the raw read says so, rather than that no password is set (#960 review).
    expect(await readSignInInfo(reply(200, { passwordRequired: false, passwordSet: true }))).toEqual({ passwordRequired: false, passwordSet: true });
    expect(await readSignInInfo(reply(404))).toBeUndefined();
    expect(await readSignInInfo(reply(503))).toBeUndefined();
    expect(await readSignInInfo((async () => new Response('<html>', { status: 200 })) as unknown as typeof fetch)).toBeUndefined();
    expect(await readSignInInfo((async () => { throw new TypeError('Failed to fetch'); }) as unknown as typeof fetch)).toBeUndefined();
  });

  it('ends the session at the hub when the window locks', async () => {
    calls.length = 0;
    await endSession('tok', reply(200, {}));
    expect(calls[0]!.url).toBe('/api/session');
    expect(calls[0]!.init!.method).toBe('DELETE');
    expect((calls[0]!.init!.headers as Record<string, string>).authorization).toBe('Bearer tok');
  });

  it('keeps a newer sign-in when a previous window finishes signing out', async () => {
    const localStorage = { getItem: vi.fn(() => 'new-token'), removeItem: vi.fn() };
    vi.stubGlobal('window', { localStorage });
    try {
      await endSession('old-token', reply(200, {}));
      expect(localStorage.removeItem).not.toHaveBeenCalled();
      await endSession('new-token', reply(200, {}));
      expect(localStorage.removeItem).toHaveBeenCalledOnce();
    } finally { vi.unstubAllGlobals(); }
  });

  it('waits for the hub before using a #code= link, and keeps the code when the password is needed', async () => {
    const sent: string[] = [];
    const kept: string[] = [];
    await signInFromLink('AB12-CD34', async () => ({ passwordRequired: true, passwordSet: true }), (c) => sent.push(c), (c) => kept.push(c));
    expect([sent, kept]).toEqual([[], ['AB12-CD34']]);
    await signInFromLink('EF56-GH78', async () => ({ passwordRequired: false, passwordSet: true }), (c) => sent.push(c), (c) => kept.push(c));
    expect([sent, kept]).toEqual([['EF56-GH78'], ['AB12-CD34']]);
  });

  it('maps set-password answers', async () => {
    expect(await setPassword('t', 'x', undefined, reply(401))).toEqual({ ok: false, reason: 'refused' });
    expect(await setPassword('t', 'x', undefined, reply(429))).toEqual({ ok: false, reason: 'too-many' });
    expect(await setPassword('t', 'x', undefined, reply(503))).toEqual({ ok: false, reason: 'busy' });
    calls.length = 0;
    expect(await setPassword('t', 'new password', 'old one', reply(200, { revoked: 2 }))).toEqual({ ok: true });
    expect(JSON.parse(calls[0]!.init!.body as string)).toEqual({ password: 'new password', current: 'old one' });
    expect(await setPassword('t', 'short', undefined, reply(400, { code: 'password.too_short' }))).toEqual({ ok: false, reason: 'too-short' });
  });
});

describe('where you are signed in (ADR-0067 rung 5)', () => {
  const id = 'a'.repeat(32);
  const row = { id, createdMs: 1, expiresMs: 2, origin: 'code 203.0.113.7 firefox/android', current: true };
  const answer = (status: number, body?: unknown) => (async () => new Response(body === undefined ? '' : JSON.stringify(body), { status })) as unknown as typeof fetch;

  it('lists the sessions with the bearer and keeps the public names', async () => {
    let seen: RequestInit | undefined;
    const f = (async (_u: string, init?: RequestInit) => { seen = init; return new Response(JSON.stringify({ sessions: [row], publicNames: ['agora.example.com', 7] })); }) as unknown as typeof fetch;
    expect(await listSessions('tok', f)).toEqual({ sessions: [row], publicNames: ['agora.example.com'] });
    expect((seen?.headers as Record<string, string>).authorization).toBe('Bearer tok');
    expect(await listSessions('tok', answer(200, { sessions: [row] }))).toEqual({ sessions: [row], publicNames: [] });
  });
  it('accepts only a boolean listener hint and keeps old hubs unknown', async () => {
    for (const loopbackOnly of [true, false]) {
      expect(await listSessions('tok', answer(200, { sessions: [], loopbackOnly }))).toEqual({ sessions: [], publicNames: [], loopbackOnly });
    }
    for (const loopbackOnly of ['true', 1, null, {}, []]) {
      expect(await listSessions('tok', answer(200, { sessions: [], loopbackOnly }))).toEqual({ sessions: [], publicNames: [] });
    }
    expect(await listSessions('tok', answer(200, { sessions: [] }))).toEqual({ sessions: [], publicNames: [] });
  });


  it('says nothing for a refusal, a failure or an answer of another shape', async () => {
    expect(await listSessions('tok', answer(401))).toBeUndefined();
    expect(await listSessions('tok', answer(200, { sessions: [{ ...row, id: 'short' }] }))).toBeUndefined();
    expect(await listSessions('tok', answer(200, { sessions: 'no' }))).toBeUndefined();
    expect(await listSessions('tok', (async () => { throw new Error('down'); }) as unknown as typeof fetch)).toBeUndefined();
  });

  it('ends one by its id, telling an ended one from a failure', async () => {
    let url = '';
    const f = (async (u: string, init?: RequestInit) => { url = `${init?.method} ${u}`; return new Response('{}'); }) as unknown as typeof fetch;
    expect(await endOwnSession('tok', id, f)).toBe('ok');
    expect(url).toBe(`DELETE /api/sessions/${id}`);
    expect(await endOwnSession('tok', id, answer(404))).toBe('gone');
    expect(await endOwnSession('tok', id, answer(500))).toBe('failed');
    // A malformed id never reaches the hub.
    expect(await endOwnSession('tok', '../session', f)).toBe('gone');
  });
});
