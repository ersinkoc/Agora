// @vitest-environment jsdom
// ADR-0067 rungs 4 and 5: where the person is signed in, Sign out for any session but this window's, and the public address said in
// every window while it is on.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { SessionInfo, SignedIn } from '../net/session';
import { browserName, PublicNames, PublicReach, SignedInSettings } from './SignedIn';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const here: SessionInfo = { id: 'a'.repeat(32), createdMs: 1, expiresMs: 9, origin: 'passkey 127.0.0.1 chrome/linux', current: true };
const phone: SessionInfo = { id: 'b'.repeat(32), createdMs: 2, expiresMs: 9, origin: 'code 203.0.113.7 firefox/android', current: false };

let root: Root;
let host: HTMLDivElement;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });
const button = (label: string) => host.querySelector(`button[aria-label="${label}"]`) as HTMLButtonElement | null;

describe('where you are signed in', () => {
  it('lists each session, marks this window and offers Sign out only for the others', async () => {
    const load = vi.fn(async (): Promise<SignedIn> => ({ sessions: [phone, here], publicNames: [] }));
    await act(async () => { root.render(<SignedInSettings load={load} end={vi.fn()} now={10} />); });
    expect(host.querySelectorAll('[data-session]')).toHaveLength(2);
    expect(host.textContent).toContain('Firefox on Android');
    expect(host.textContent).toContain('203.0.113.7');
    expect(host.textContent).toContain('This window');
    expect(host.textContent).toContain('with a passkey');
    expect(button('Sign out Firefox on Android')).not.toBeNull();
    expect(button('Sign out Chrome on Linux')).toBeNull();
    expect(load).toHaveBeenCalledTimes(1);
  });

  it('signs one out and loads the list again; a failure says so on its row', async () => {
    let sessions = [phone, here];
    const load = vi.fn(async (): Promise<SignedIn> => ({ sessions, publicNames: [] }));
    const end = vi.fn(async () => { sessions = [here]; return 'ok' as const; });
    await act(async () => { root.render(<SignedInSettings load={load} end={end} now={10} />); });
    await act(async () => { button('Sign out Firefox on Android')?.click(); });
    expect(end).toHaveBeenCalledWith(phone.id);
    expect(host.querySelectorAll('[data-session]')).toHaveLength(1);
    expect(host.textContent).toContain('1 session');
    expect(host.textContent).not.toContain("You're signed in only here.");

    const again = vi.fn(async (): Promise<SignedIn> => ({ sessions: [phone, here], publicNames: [] }));
    const failing = vi.fn(async () => 'failed' as const);
    await act(async () => { root.render(<SignedInSettings load={again} end={failing} now={10} />); });
    await act(async () => { button('Sign out Firefox on Android')?.click(); });
    expect(host.querySelector('[role="alert"]')?.textContent).toBe('It was not signed out. Try again in a moment.');
  });

  // t-13635 row 10: a Sign out with no answer may have signed it out: the row says so and how to make sure, never that it was not.
  it('says a Sign out with no answer may have signed it out, and how to make sure', async () => {
    const load = vi.fn(async (): Promise<SignedIn> => ({ sessions: [phone, here], publicNames: [] }));
    const unanswered = vi.fn(async () => 'unanswered' as const);
    await act(async () => { root.render(<SignedInSettings load={load} end={unanswered} now={10} />); });
    await act(async () => { button('Sign out Firefox on Android')?.click(); });
    expect(host.querySelector('[role="alert"]')).toBeNull();
    expect(host.querySelector('[data-session] [role="status"]')?.textContent).toBe(t('sessions-sign-out-lost'));
    expect(t('sessions-sign-out-lost')).not.toBe('sessions-sign-out-lost');
  });

  it('says so when the list cannot be loaded', async () => {
    await act(async () => { root.render(<SignedInSettings load={async () => undefined} end={vi.fn()} />); });
    expect(host.querySelector('[role="alert"]')?.textContent).toBe('The list could not be loaded. Try again in a moment.');
  });

  it('names browsers from the hub\'s words and shows anything else with its hidden characters visible', () => {
    expect(browserName('terminal/macos')).toBe('Terminal client, macOS');
    expect(browserName('terminal/other')).toBe('Terminal client');
    expect(browserName('safari/ios')).toBe('Safari on iOS');
    expect(browserName('other/other')).toBe('Another browser');
    expect(browserName('')).toBe('A browser');
    expect(browserName('evil‮/linux')).toBe('evil\\u{202e} on Linux');
  });

  it('says the public address while there is one, and nothing otherwise', async () => {
    await act(async () => { root.render(<PublicReach names={[]} variant="bar" />); });
    expect(host.querySelector('[data-public-reach]')).toBeNull();
    await act(async () => { root.render(<PublicReach names={['agora.example.com']} variant="bar" />); });
    const link = host.querySelector('[data-public-reach]');
    expect(link?.textContent).toBe('Reachable from the internet at agora.example.com');
    expect(link?.getAttribute('href')).toBe('#/device/sessions');
  });

  it('takes the names App provides once, so every screen says it without being handed them', async () => {
    await act(async () => { root.render(<PublicNames.Provider value={['a.example', 'b.example']}><PublicReach variant="row" /></PublicNames.Provider>); });
    expect(host.querySelector('[data-public-reach]')?.textContent).toBe('Reachable from the internet at a.example, b.example');
    await act(async () => { root.render(<PublicNames.Provider value={[]}><PublicReach variant="row" /></PublicNames.Provider>); });
    expect(host.querySelector('[data-public-reach]')).toBeNull();
  });
});
