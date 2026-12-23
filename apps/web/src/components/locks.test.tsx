// @vitest-environment jsdom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import { setLanguage, t } from '../i18n';
import { setPassword } from '../net/session';
import { SignInPage } from '../screens';
import { DevicePage } from '../pages/DevicePage';
import { Console } from './Console';
import { ScreenPasswordSettings } from './Locks';
import { demoSource } from '../terminal/source';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

describe('screen password in the window', () => {
  beforeEach(() => setLanguage('en'));

  it('asks for the password only when the hub says this browser needs it', () => {
    const without = renderToStaticMarkup(<SignInPage onSubmit={() => {}} />);
    expect(without).not.toContain('type="password"');
    const required = renderToStaticMarkup(<SignInPage onSubmit={() => {}} passwordRequired />);
    expect(required).toContain('type="password"');
    expect(required).toContain('Screen password');
    expect(required).toContain('autoComplete="current-password"');
  });

  it('has a Lock button in the title bar when signed in, and none without a session', () => {
    const props = { agents: [], machines: [], approvals: [], messages: [], terminalFor: () => demoSource('x'), onOpen: () => {}, onResolve: () => {}, link: 'live' as const };
    // A quiet icon since ADR-0024 Amendment D decision 4: its word is its name.
    expect(renderToStaticMarkup(<Console {...props} onLock={() => {}} />)).toContain('aria-label="Lock"');
    expect(renderToStaticMarkup(<Console {...props} />)).not.toContain('aria-label="Lock"');
  });

  it('says the window was locked and that agents keep running, only after a lock (t-5395)', () => {
    const after = renderToStaticMarkup(<SignInPage onSubmit={() => {}} locked />);
    expect(after).toContain('Locked. Agents keep running.');
    expect(after.indexOf('Locked. Agents keep running.')).toBeLessThan(after.indexOf('agora hub login'));
    expect(renderToStaticMarkup(<SignInPage onSubmit={() => {}} />)).not.toContain('Locked.');
    setLanguage('tr');
    expect(renderToStaticMarkup(<SignInPage onSubmit={() => {}} locked />)).toContain('Kilitlendi. Ajanlar çalışmaya devam ediyor.');
    setLanguage('en');
  });

  it('keeps a code from a link in the form when the password is still needed', () => {
    const html = renderToStaticMarkup(<SignInPage onSubmit={() => {}} passwordRequired initialCode="AB12-CD34" />);
    expect(html).toContain('value="AB12-CD34"');
    expect(html).toContain('type="password"');
  });

  it('asks for the password before adding a passkey from another machine', () => {
    const add = async () => ({ ok: true as const });
    expect(renderToStaticMarkup(<DevicePage device={undefined} only="sign-in" onAddPasskey={add} />)).not.toContain('type="password"');
    const away = renderToStaticMarkup(<DevicePage device={undefined} only="sign-in" onAddPasskey={add} passkeyNeedsPassword />);
    expect(away).toContain('name="passkey-password"');
    expect(away).toMatch(/<button[^>]*disabled=""[^>]*>(?:<svg.*?<\/svg>)?Add a passkey/);
  });

  it('keeps password fields closed and still offers the idle lock', () => {
    const set = async () => ({ ok: true as const });
    const first = renderToStaticMarkup(<ScreenPasswordSettings passwordSet={false} onSet={set} idle={0} onIdle={() => {}} />);
    expect(first).not.toContain('type="password"');
    expect(first).toContain('Set password');
    expect(first).toMatch(/<option value="0" selected="">Never<\/option>/);
    const change = renderToStaticMarkup(<ScreenPasswordSettings passwordSet onSet={set} idle={10} onIdle={() => {}} />);
    expect(change).not.toContain('type="password"');
    expect(change).toContain('Change password');
    expect(change).toMatch(/<option value="10" selected="">After 10 minutes<\/option>/);
  });
  it('asks deliberately to edit, clears cancelled values, and reports a successful save', async () => {
    const host = document.createElement('div');
    document.body.append(host);
    const root = createRoot(host);
    const onSet = vi.fn(async () => ({ ok: true as const }));
    const button = (text: string) => [...host.querySelectorAll('button')].find((item) => item.textContent === text)!;
    const field = (name: string) => host.querySelector<HTMLInputElement>(`input[name="${name}"]`)!;
    const fill = (name: string, value: string) => act(() => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set?.call(field(name), value);
      field(name).dispatchEvent(new Event('input', { bubbles: true }));
    });
    try {
      act(() => root.render(<ScreenPasswordSettings passwordSet onSet={onSet} idle={0} onIdle={() => {}} />));
      act(() => button('Change password…').click());
      expect(document.activeElement).toBe(field('current'));
      fill('current', 'current fixture');
      act(() => button('Cancel').click());
      expect(host.querySelector('input[type=password]')).toBeNull();
      expect(onSet).not.toHaveBeenCalled();
      expect(document.activeElement).toBe(button('Change password…'));

      act(() => button('Change password…').click());
      expect(field('current').value).toBe('');
      fill('current', 'current fixture');
      fill('new', 'new fixture password');
      fill('again', 'new fixture password');
      await act(async () => { button('Change password').click(); });
      expect(onSet).toHaveBeenCalledWith('new fixture password', 'current fixture');
      expect(host.querySelector('input[type=password]')).toBeNull();
      expect(host.querySelector('[role=status]')?.textContent).toContain('Saved.');
    } finally {
      act(() => root.unmount());
      host.remove();
    }
  });

});

// F519012 (t-14027): a password change whose answer is lost (sent or not, unknown) says the password may have been changed, never that
// your Agora was not reached; an answer that says it failed still says so.
describe('a lost answer to a screen password change', () => {
  beforeEach(() => setLanguage('en'));
  it('is not said to have failed', async () => {
    let reached = false;
    expect(await setPassword('tok', 'new-password-1', 'old-password-1', (async () => { reached = true; throw new TypeError('Failed to fetch'); }) as typeof fetch))
      .toEqual({ ok: false, reason: 'unanswered' });
    expect(reached).toBe(true);
    expect(await setPassword('tok', 'new-password-1', 'old-password-1', (async () => new Response('', { status: 500 })) as typeof fetch))
      .toEqual({ ok: false, reason: 'failed' });
    expect(t('password-unanswered')).not.toBe(t('password-failed'));
    expect(t('password-unanswered')).toContain('may have been changed');
  });
  // The first password (none set before): a lost answer there means every other window may be asked for the password just typed.
  it('is said the same way for a first password, in the form', async () => {
    let sent: unknown;
    const lost = (async (_url: unknown, init?: RequestInit) => { sent = JSON.parse(String(init?.body)); throw new TypeError('Failed to fetch'); }) as typeof fetch;
    const host = document.createElement('div');
    document.body.append(host);
    const root = createRoot(host);
    const onSet = vi.fn((password: string, current?: string) => setPassword('tok', password, current, lost));
    const button = (text: string) => [...host.querySelectorAll('button')].find((item) => item.textContent === text)!;
    const field = (name: string) => host.querySelector<HTMLInputElement>(`input[name="${name}"]`)!;
    const fill = (name: string, value: string) => act(() => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set?.call(field(name), value);
      field(name).dispatchEvent(new Event('input', { bubbles: true }));
    });
    try {
      act(() => root.render(<ScreenPasswordSettings passwordSet={false} onSet={onSet} idle={0} onIdle={() => {}} />));
      act(() => button('Set password…').click());
      expect(field('current')).toBeNull();
      fill('new', 'first fixture password');
      fill('again', 'first fixture password');
      await act(async () => { button('Set password').click(); });
      expect(onSet).toHaveBeenCalledWith('first fixture password', undefined);
      expect(sent).toEqual({ password: 'first fixture password' });
      expect(host.querySelector('[role=alert]')?.textContent).toBe(t('password-unanswered'));
    } finally {
      act(() => root.unmount());
      host.remove();
    }
  });
});
