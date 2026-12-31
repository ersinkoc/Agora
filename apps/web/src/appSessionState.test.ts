// F518911: every piece of App's own state is either forgotten when a session ends (`forgetSessionState`, beside forgetSession('end') in the
// connection effect's cleanup: Lock, a refused session, another hub) or kept, with why. A new useState in App fails here until it is put in
// one of the two lists below, and a session one must be reset in `forgetSessionState` to its first value.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';

/** Forgotten when the session ends: a person's data, or a window or question they opened. */
const SESSION = [
  'cardDesigns', 'palette', 'clipboardOpening', 'clipboardEnrollment', 'clipboardDenied', 'pluginsOpen', 'behind', 'pairListener',
  'directory', 'prints', 'later', 'signInLater', 'recordDraft', 'recordLater', 'signing', 'proven', 'notice', 'shareFailures', 'untrustedApprovals',
  'starting', 'publicNames', 'anchorWorkspaces', 'flowsHidden', 'flowAsked', 'flowBoard', 'rich',
];
/** Kept, and why. */
const KEPT: Record<string, string> = {
  hub: 'the session itself: the lock and sign-in flows set it',
  locked: 'whether this window was locked: the sign-in page reads it',
  live: 'the view: the lock sets it undefined, the next connection fills it',
  link: 'the connection’s state',
  api: 'the connection: the effect’s cleanup sets it undefined',
  role: 'the effect’s cleanup resets it',
  hubCapabilities: 'the effect’s cleanup resets it',
  storedDevice: 'this browser’s own key, or that it could keep none',
  deviceFingerprint: 'this browser’s own key’s fingerprint',
  lostGrants: 'a one-time offer to give back the typing grants a machine lost; shown only for grants the signed-in person’s own devices signed (ownLost), so it never shows to another person, and the same person keeps it over a Lock',
};

const app = readFileSync(join(__dirname, 'App.tsx'), 'utf8');
const states = [...app.matchAll(/^ {2}const \[(\w+), (set\w+)\] = useState/gm)].map((m) => ({ name: m[1] as string, setter: m[2] as string }));
const body = /const forgetSessionState = \(\) => \{([^]*?)\n {2}\};/.exec(app)?.[1] ?? '';

describe('App’s own state at the end of a session (F518911)', () => {
  it('sorts every useState of App into forgotten or kept', () => {
    const unsorted = states.filter((s) => !SESSION.includes(s.name) && !(s.name in KEPT)).map((s) => s.name);
    expect(unsorted, `App state not sorted: ${unsorted.join(', ')}. Add it to SESSION (and reset it in forgetSessionState) or to KEPT with why`).toEqual([]);
    const gone = [...SESSION, ...Object.keys(KEPT)].filter((n) => !states.some((s) => s.name === n));
    expect(gone, `no longer in App: ${gone.join(', ')}`).toEqual([]);
  });

  it('resets every session one in forgetSessionState, and calls it with forgetSession at the session’s end', () => {
    expect(body).not.toBe('');
    const missing = states.filter((s) => SESSION.includes(s.name) && !new RegExp(`\\b${s.setter}\\(`).test(body)).map((s) => s.setter);
    expect(missing, `not reset in forgetSessionState: ${missing.join(', ')}`).toEqual([]);
    expect(app).toMatch(/forgetSession\('end'\); forgetSessionState\(\); \};/);
  });
});
