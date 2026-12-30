// @vitest-environment jsdom
// Settings › Notifications (t-3703, regroup §2): one section for the browser's or the app's notifications, sounds and "Tell me when",
// written to the stores the old cards used.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../../../i18n';
import { attentionPrefs } from '../../../net/attention';
import { desktopNotifyPrefs, DESKTOP_NOTIFY_DEFAULTS } from '../../../net/desktopNotify';
import { soundPrefs } from '../../../net/sounds';
import { tellsWhen } from '../../../net/tellWhen';
import { browserNotifyHint, NotificationsSection } from './NotificationsSection';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => {
  setLanguage('en');
  localStorage.clear();
  attentionPrefs.reset();
  desktopNotifyPrefs.set(DESKTOP_NOTIFY_DEFAULTS);
  soundPrefs.set({ on: false, finished: true, needsYou: true });
  host = document.createElement('div'); document.body.append(host); root = createRoot(host);
});
afterEach(() => { act(() => root.unmount()); host.remove(); vi.unstubAllGlobals(); });

const notification = (permission: NotificationPermission, answer: NotificationPermission = permission) => {
  const requestPermission = vi.fn(async () => { stub.permission = answer; return answer; });
  const stub = { permission, requestPermission };
  vi.stubGlobal('Notification', stub);
  return requestPermission;
};
const draw = (props: Parameters<typeof NotificationsSection>[0] = {}) => act(() => root.render(<NotificationsSection safe={false} {...props} />));
const segment = (label: string) => [...host.querySelectorAll<HTMLButtonElement>('[role="radio"]')].find((b) => b.textContent === label);
const check = (label: string) => [...host.querySelectorAll('label')].find((l) => l.textContent === label)?.querySelector('input');
const text = () => host.textContent ?? '';

describe('Settings › Notifications', () => {
  it('offers the browser\'s notifications as Off, Without names and With names, and no card or banner choice', () => {
    notification('granted');
    draw({ inApp: false });
    expect(['Off', 'Without names', 'With names'].map((l) => segment(l)?.getAttribute('aria-checked'))).toEqual(['true', 'false', 'false']);
    expect(text()).not.toContain('Banner');
    act(() => segment('With names')?.click());
    expect(attentionPrefs.notify()).toBe('named');
    expect(text()).toContain('may show them on a locked screen');
  });

  it('asks the browser only when a choice needs it, and stays off when it is refused', async () => {
    const ask = notification('default', 'denied');
    draw({ inApp: false });
    expect(ask).not.toHaveBeenCalled();
    await act(async () => { segment('Without names')?.click(); });
    expect(ask).toHaveBeenCalledOnce();
    expect(attentionPrefs.notify()).toBe('off');
    expect(segment('Off')?.disabled).toBe(true);
    expect(text()).toContain('Notifications are off for this page');
  });

  it('turns on the app\'s own notifications in the desktop app, and one "Tell me when" writes sounds and the app alike', () => {
    draw({ inApp: true });
    expect(segment('Without names')).toBeUndefined();
    // The window's own line says that an agent finished, so that choice is there with everything off; "needs you" would do nothing.
    expect(check('An agent finishes')?.checked).toBe(true);
    expect(check('An agent needs you')).toBeFalsy();
    act(() => (host.querySelector('[role="switch"]') as HTMLElement | null)?.click());
    expect(desktopNotifyPrefs.get().on).toBe(true);
    expect(text()).toContain('Tell me when');
    act(() => check('An agent finishes')?.click());
    expect(soundPrefs.get().finished).toBe(false);
    expect(desktopNotifyPrefs.get().finished).toBe(false);
    expect(check('An agent needs you')?.checked).toBe(true);
  });

  it('resets the saved browser notification choice to Off without asking permission', () => {
    const ask = notification('granted');
    attentionPrefs.setNotify('generic');
    draw({ inApp: false });
    const reset = [...host.querySelectorAll('button')].find((button) => button.textContent === 'Reset to Off');
    expect(reset).toBeDefined();
    act(() => reset?.click());
    expect(attentionPrefs.notify()).toBe('off');
    expect(segment('Off')?.getAttribute('aria-checked')).toBe('true');
    expect(ask).not.toHaveBeenCalled();
  });

  it('excludes disabled notification and sound choices in safe mode', () => {
    desktopNotifyPrefs.set({ on: true });
    soundPrefs.set({ on: true });
    draw({ inApp: true, safe: true });
    expect([...host.querySelectorAll<HTMLButtonElement>('[role="switch"]')].every((button) => button.disabled)).toBe(true);
    expect(host.querySelector('.settings-row-reset')).toBeNull();
    expect(text()).not.toContain('Reset this section');
    expect(desktopNotifyPrefs.get().on).toBe(true);
    expect(soundPrefs.get().on).toBe(true);
  });

  it('says why under each choice, and reads one "Tell me when" from either store', () => {
    expect(browserNotifyHint('unsupported', 'off')).toBe('attention-notify-unsupported');
    expect(browserNotifyHint('denied', 'off')).toBe('attention-notify-blocked');
    expect(browserNotifyHint('granted', 'generic')).toBe('attention-notify-on');
    expect(browserNotifyHint('granted', 'named')).toBe('attention-notify-names-warn');
    expect(browserNotifyHint('default', 'off')).toBe('attention-notify-hint');
    const quiet = { finished: false, needsYou: true };
    expect(tellsWhen(quiet, DESKTOP_NOTIFY_DEFAULTS, 'finished')).toBe(true);
    expect(tellsWhen(quiet, undefined, 'finished')).toBe(false);
  });
});
