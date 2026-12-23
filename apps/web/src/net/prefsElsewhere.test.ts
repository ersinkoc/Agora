// @vitest-environment jsdom
// t-13718: a setting changed in another window of this browser holds in this one too, as the sounds' do (#1232). Each window decides
// alone whether to tell, so one that kept "off" in memory after the person turned notifications on elsewhere told nobody.
import { afterEach, describe, expect, it } from 'vitest';
import { attentionPrefs } from './attention';
import { desktopNotifyPrefs } from './desktopNotify';

// Another window wrote the storage: the browser sends this window a storage event (and the storage holds the new value).
function elsewhere(key: string, value: string) {
  localStorage.setItem(key, value);
  window.dispatchEvent(new StorageEvent('storage', { key, newValue: value }));
}

afterEach(() => { localStorage.clear(); attentionPrefs.reset(); desktopNotifyPrefs.reset(); });

describe('settings changed in another window', () => {
  it('background notifications, the attention mode and the reminders follow', () => {
    expect(attentionPrefs.notify()).toBe('off');
    let heard = 0;
    const stop = attentionPrefs.subscribe(() => { heard++; });
    elsewhere('agora.attention.notify', 'generic');
    expect(attentionPrefs.notify()).toBe('generic');
    elsewhere('agora.attention.remind', '30');
    expect(attentionPrefs.remind()).toBe(30);
    expect(heard).toBeGreaterThanOrEqual(2);
    stop();
  });

  it("the desktop app's notifications follow", () => {
    expect(desktopNotifyPrefs.get().on).toBe(false);
    elsewhere('agora.desktop-notify.v1', JSON.stringify({ on: true, finished: true, needsYou: true }));
    expect(desktopNotifyPrefs.get().on).toBe(true);
  });

  it('a cleared storage reads every default again', () => {
    attentionPrefs.setNotify('named');
    localStorage.clear();
    window.dispatchEvent(new StorageEvent('storage', { key: null }));
    expect(attentionPrefs.notify()).toBe('off');
  });
});
