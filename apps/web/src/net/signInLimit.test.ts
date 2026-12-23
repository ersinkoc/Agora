// F518131: a hub that goes silent after the request arrived (its machine falls asleep) left the sign-in screen waiting without a word.
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { signInWithPasskey } from './passkey';
import { askToSignIn, endOwnSession, pollApproval, readSignInInfo, signIn } from './session';

let limits: { ms: number; end: () => void }[] = [];
beforeEach(() => {
  limits = [];
  vi.spyOn(AbortSignal, 'timeout').mockImplementation((ms) => {
    const c = new AbortController();
    limits.push({ ms, end: () => c.abort(new DOMException('late', 'TimeoutError')) });
    return c.signal;
  });
});
afterEach(() => { vi.restoreAllMocks(); });

// As a browser's fetch: no answer ever comes, and only the request's own signal ends it.
const silent = ((_: string, init?: RequestInit) => new Promise((_ok, no) => {
  const end = () => no(init?.signal?.reason);
  if (init?.signal?.aborted) end();
  else init?.signal?.addEventListener('abort', end);
})) as typeof fetch;
// The head of an answer arrives, its body never does.
const half = ((_: string, init?: RequestInit) => Promise.resolve({
  ok: true, status: 200, headers: new Headers(),
  json: () => silent('', init),
})) as unknown as typeof fetch;

const credentials = { create: vi.fn(), get: vi.fn() };
const asks: [string, (f: typeof fetch) => Promise<unknown>, unknown][] = [
  ['a code', (f) => signIn('ABCD-EFGH', undefined, f), { ok: false, reason: 'failed' }],
  ['what the screen needs to know', (f) => readSignInInfo(f), undefined],
  ['asking the owner', (f) => askToSignIn('Safari on Mac', f), { ok: false, reason: 'failed' }],
  ['looking for the owner\'s answer', (f) => pollApproval({ id: 'a', token: 't' }, f), { state: 'retry', seconds: 5 }],
  ['a passkey', (f) => signInWithPasskey({ fetcher: f, credentials }), { ok: false, reason: 'failed' }],
];

for (const [name, ask, says] of asks) {
  for (const [kind, hub] of [['nothing', silent], ['half an answer', half]] as const) {
    it(`${name}: ends after 30 s when ${kind} comes`, async () => {
      const got = ask(hub);
      await vi.waitFor(() => expect(limits).toHaveLength(1));
      expect(limits[0]?.ms).toBe(30_000);
      limits[0]?.end();
      expect(await got).toEqual(says);
    });
  }
}

it('a browser without the limit still signs in', async () => {
  vi.spyOn(AbortSignal, 'timeout').mockRestore();
  const own = AbortSignal.timeout;
  // @ts-expect-error older WebKit has no such function
  AbortSignal.timeout = undefined;
  try {
    const hub = (() => Promise.resolve(new Response(JSON.stringify({ token: 'x' })))) as typeof fetch;
    expect(await signIn('ABCD-EFGH', undefined, hub)).toEqual({ ok: true, token: 'x' });
  } finally { AbortSignal.timeout = own; }
});

it('other requests have no limit of their own', async () => {
  void endOwnSession('t', '0'.repeat(32), silent);
  expect(limits).toHaveLength(0);
});
