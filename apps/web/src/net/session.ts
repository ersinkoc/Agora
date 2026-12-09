// Where the hub is and how this browser proves itself. The hub serves this app, so its address is our own origin.
// Signing in trades a one-time code (`agora hub login`, typed in or given as `#code=...`, a fragment that is never sent
// to a server) for a session token via POST /api/session, kept in this browser; it lasts 30 days on the hub, extended on use.
// A long-lived token can still be given as `#token=...` for scripts and development. A passkey (net/passkey.ts) signs in
// without a code once one has been added.

export interface HubConnection { url: string; token: string }

const KEY = 'agora.hubToken';

export function readToken(hash: string, store: Pick<Storage, 'getItem' | 'setItem'> | undefined): { token?: string; rest: string } {
  const m = /^#token=([^&]+)(?:&(.*))?$/.exec(hash);
  if (m) {
    try {
      const token = decodeURIComponent(m[1] as string);
      try { store?.setItem(KEY, token); } catch { /* private mode: the token lasts until reload */ }
      return { token, rest: m[2] ? `#${m[2]}` : '' };
    } catch { /* malformed fragment: keep the saved token */ }
  }
  let saved: string | null = null;
  try { saved = store?.getItem(KEY) ?? null; } catch { /* unavailable */ }
  return { token: saved ?? undefined, rest: hash };
}

export function hubConnection(): HubConnection | undefined {
  let store: Storage | undefined;
  try { store = window.localStorage; } catch { store = undefined; }
  const { token, rest } = readToken(window.location.hash, store);
  if (!token) return undefined;
  if (rest !== window.location.hash) {
    window.history.replaceState(null, '', window.location.pathname + window.location.search + rest);
  }
  const scheme = window.location.protocol === 'https:' ? 'wss' : 'ws';
  return { url: `${scheme}://${window.location.host}/`, token };
}

export type SignInResult = { ok: true; token: string } | { ok: false; reason: 'refused' | 'too-many' | 'busy' | 'failed' };

// Trades a one-time code (and, from another machine, the screen password: ADR-0067) for a session token and remembers it in this browser.
export async function signIn(code: string, password?: string, fetcher: typeof fetch = fetch): Promise<SignInResult> {
  try {
    const r = await fetcher('/api/session', {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify(password ? { code: code.trim(), password } : { code: code.trim() }),
    });
    if (r.status === 401) return { ok: false, reason: 'refused' };
    if (r.status === 429) return { ok: false, reason: 'too-many' };
    if (r.status === 503) return { ok: false, reason: 'busy' };
    if (!r.ok) return { ok: false, reason: 'failed' };
    const body = (await r.json()) as { token?: unknown };
    if (typeof body.token !== 'string' || body.token.length === 0) return { ok: false, reason: 'failed' };
    rememberToken(body.token);
    return { ok: true, token: body.token };
  } catch {
    return { ok: false, reason: 'failed' };
  }
}

// Keeps a session token in this browser (30 days, extended on use; sign out forgets it).
export function rememberToken(token: string): void {
  try { window.localStorage.setItem(KEY, token); } catch { /* private mode: lasts until reload */ }
}

export function forgetToken(expected?: string): void {
  try {
    if (expected === undefined || window.localStorage.getItem(KEY) === expected) window.localStorage.removeItem(KEY);
  } catch { /* unavailable */ }
}

// `#code=XXXX-XXXX` in the address: returns the code and the rest of the fragment.
export function readCode(hash: string): { code?: string; rest: string } {
  const m = /^#code=([^&]+)(?:&(.*))?$/.exec(hash);
  if (!m) return { rest: hash };
  try {
    return { code: decodeURIComponent(m[1] as string), rest: m[2] ? `#${m[2]}` : '' };
  } catch {
    return { rest: hash };
  }
}

// What the sign-in screen needs to know before it asks: does this hub want the screen password from here (it never does from its own
// machine), and is one set at all. An older hub answers with the page itself or nothing: then no password is asked.
export interface SignInInfo { passwordRequired: boolean; passwordSet: boolean }

// `undefined` when there is no answer: the hub is unreachable, failed, or is an older hub that answers with the page itself.
export async function readSignInInfo(fetcher: typeof fetch = fetch): Promise<SignInInfo | undefined> {
  try {
    const r = await fetcher('/api/session', { method: 'GET', headers: { accept: 'application/json' } });
    if (!r.ok) return undefined;
    const body = (await r.json()) as { passwordRequired?: unknown; passwordSet?: unknown };
    return { passwordRequired: body.passwordRequired === true, passwordSet: body.passwordSet === true };
  } catch {
    return undefined;
  }
}

// What the sign-in screen goes by: without an answer, no password is asked (the hub still refuses a sign-in that needs one).
export const NO_PASSWORD: SignInInfo = { passwordRequired: false, passwordSet: false };
export async function signInInfo(fetcher: typeof fetch = fetch): Promise<SignInInfo> {
  return (await readSignInInfo(fetcher)) ?? NO_PASSWORD;
}

// Ends this session at the hub ("Lock" in the window, or the idle lock) and forgets it here. Agents are not touched.
export async function endSession(token: string, fetcher: typeof fetch = fetch): Promise<void> {
  forgetToken(token);
  try {
    await fetcher('/api/session', { method: 'DELETE', headers: { authorization: `Bearer ${token}` } });
  } catch { /* the hub is unreachable: the session ends when it expires */ }
}

export type PasswordResult = { ok: true } | { ok: false; reason: 'refused' | 'too-many' | 'too-short' | 'busy' | 'failed' };

const passwordReply = async (r: Response): Promise<PasswordResult> => {
  if (r.ok) return { ok: true };
  if (r.status === 401) return { ok: false, reason: 'refused' };
  if (r.status === 429) return { ok: false, reason: 'too-many' };
  if (r.status === 503) return { ok: false, reason: 'busy' };
  if (r.status === 400) return { ok: false, reason: 'too-short' };
  return { ok: false, reason: 'failed' };
};

// Sets or changes the screen password (owner only; `current` when one is set). Every other session of the hub ends.
export async function setPassword(token: string, password: string, current?: string, fetcher: typeof fetch = fetch): Promise<PasswordResult> {
  try {
    return await passwordReply(await fetcher('/api/password', {
      method: 'POST',
      headers: { 'content-type': 'application/json', authorization: `Bearer ${token}` },
      body: JSON.stringify(current ? { password, current } : { password }),
    }));
  } catch {
    return { ok: false, reason: 'failed' };
  }
}

// The shortest screen password the hub accepts (crates/agora-hub/src/password.rs MIN_CHARS).
export const MIN_PASSWORD = 8;

// A `#code=` link: sign in at once, unless the hub wants the screen password from this browser; then the code waits in the form
// (`keep`) for the password, and is neither sent nor counted as a miss.
export async function signInFromLink(code: string, info: () => Promise<SignInInfo>, submit: (code: string) => void, keep: (code: string) => void): Promise<void> {
  if ((await info()).passwordRequired) keep(code);
  else submit(code);
}

// ADR-0067 rung 5: one of the person's own sessions, as `GET /api/sessions` lists it. `origin` is `<way> <address> <browser>` from the
// sign-in (empty for a session older than the list); `current` is the session of this window.
export interface SessionInfo { id: string; createdMs: number; expiresMs: number; origin: string; current: boolean }
// The person's sessions, and the public names the hub is reachable at while a public proxy is on (rung 4).
export interface SignedIn { sessions: SessionInfo[]; publicNames: string[]; loopbackOnly?: boolean }

const isSession = (v: unknown): v is SessionInfo => {
  const s = v as Partial<SessionInfo> | null;
  return !!s && typeof s.id === 'string' && /^[0-9a-f]{32}$/.test(s.id) && typeof s.createdMs === 'number' && typeof s.expiresMs === 'number'
    && typeof s.origin === 'string' && typeof s.current === 'boolean';
};

// Where the holder of `token` is signed in; undefined when the hub cannot say (unreachable, refused, or an answer of another shape).
export async function listSessions(token: string, fetcher: typeof fetch = fetch): Promise<SignedIn | undefined> {
  try {
    const r = await fetcher('/api/sessions', { headers: { accept: 'application/json', authorization: `Bearer ${token}` } });
    if (!r.ok) return undefined;
    const body = await r.json() as { sessions?: unknown; publicNames?: unknown; loopbackOnly?: unknown };
    if (!Array.isArray(body.sessions) || !body.sessions.every(isSession)) return undefined;
    const names = Array.isArray(body.publicNames) ? body.publicNames.filter((n): n is string => typeof n === 'string') : [];
    return { sessions: body.sessions, publicNames: names, ...(typeof body.loopbackOnly === 'boolean' ? { loopbackOnly: body.loopbackOnly } : {}) };
  } catch {
    return undefined;
  }
}

// Ends one of the person's own sessions. 'gone': it had already ended (or is not theirs, which the hub does not tell apart).
export async function endOwnSession(token: string, id: string, fetcher: typeof fetch = fetch): Promise<'ok' | 'gone' | 'failed'> {
  if (!/^[0-9a-f]{32}$/.test(id)) return 'gone';
  try {
    const r = await fetcher(`/api/sessions/${id}`, { method: 'DELETE', headers: { authorization: `Bearer ${token}` } });
    return r.ok ? 'ok' : r.status === 404 ? 'gone' : 'failed';
  } catch {
    return 'failed';
  }
}
