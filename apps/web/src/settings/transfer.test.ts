// @vitest-environment jsdom
// t-5516 step 8: the settings file holds every register row this browser keeps and nothing kept in your Agora; it comes back the same in
// another browser, and a file this version does not read applies nothing.
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { chooseLanguage, getLanguagePreference } from '../i18n';
import { attentionPrefs } from '../net/attention';
import { appNotify, desktopNotifyPrefs } from '../net/desktopNotify';
import { idleMinutes, setIdleMinutes } from '../net/idle';
import { soundPrefs } from '../net/sounds';
import { setShowCommandNames } from '../keys/commandNames';
import { loadBarVariant, saveBarVariant } from '../shell/nav';
import { DEFAULT_PREFS, setTerminalPrefs, terminalPrefs } from '../terminal/prefs';
import { themeStore } from '../themes/store';
import { setAgentLook } from '../themes/agentLook';
import { SETTINGS_REGISTER } from './register';
import { exportSettings, importSettings, SETTINGS_FILE_MAX, TRANSFERS } from './transfer';

const fresh = () => {
  localStorage.clear();
  attentionPrefs.reset();
  soundPrefs.reset();
  desktopNotifyPrefs.reset();
  appNotify.reset();
  setTerminalPrefs(DEFAULT_PREFS);
  setIdleMinutes(0);
  saveBarVariant('icons');
  setShowCommandNames(false);
  themeStore.setMode('system');
  chooseLanguage('system');
};
beforeEach(fresh);
afterEach(fresh);

describe('the settings file', () => {
  it('holds every row this browser keeps and none kept in your Agora', () => {
    const kept = SETTINGS_REGISTER.rows.filter((r) => !r.usesHub).map((r) => r.id);
    expect(Object.keys(TRANSFERS)).toEqual(kept);
    const file = JSON.parse(exportSettings()) as { kind: string; version: number; settings: Record<string, unknown> };
    expect(file.kind).toBe('agora-settings');
    expect(file.version).toBe(1);
    expect(Object.keys(file.settings)).toEqual(kept);
    expect(file.settings).not.toHaveProperty('theme-sync');
  });

  it('brings the same choices into another browser', () => {
    themeStore.setMode('dark');
    themeStore.setShape({ corners: 'sharp', room: 'compact' });
    setAgentLook('character');
    chooseLanguage('tr');
    soundPrefs.set({ on: true, finished: false });
    attentionPrefs.setRemind(30);
    setTerminalPrefs({ lineHeight: 1.2, scrollback: 20000, copyOnSelect: true, readable: true, gpu: true, colours: 'dark' });
    setIdleMinutes(30);
    setShowCommandNames(true);
    saveBarVariant('labels');
    const text = exportSettings();
    fresh();
    expect(terminalPrefs().lineHeight).toBe(1);
    const r = importSettings(text);
    expect(r).toEqual({ bad: false, applied: 18, skipped: 0, notNow: [] });
    expect(loadBarVariant()).toBe('labels');
    expect(themeStore.state().mode).toBe('dark');
    expect(themeStore.shape()).toMatchObject({ corners: 'sharp', room: 'compact' });
    expect(getLanguagePreference()).toBe('tr');
    expect(soundPrefs.get()).toMatchObject({ on: true, finished: false, needsYou: true });
    expect(desktopNotifyPrefs.get()).toMatchObject({ finished: false, needsYou: true });
    expect(attentionPrefs.remind()).toBe(30);
    expect(terminalPrefs()).toEqual({ lineHeight: 1.2, scrollback: 20000, copyOnSelect: true, readable: true, gpu: true, colours: 'dark' });
    expect(idleMinutes()).toBe(30);
    expect(localStorage.getItem('ui.keys.showCommandNames')).toBe('true');
    expect(exportSettings()).toBe(text);
  });

  it('turns on the browser\'s notifications only where the browser allowed them', () => {
    const text = JSON.stringify({ kind: 'agora-settings', version: 1, settings: { 'background-notifications': 'named' } });
    expect(importSettings(text)).toEqual({ bad: false, applied: 0, skipped: 0, notNow: ['background-notifications'] });
    expect(attentionPrefs.notify()).toBe('off');
  });

  // t-13635 row 3: inside the desktop app, Notifications in the background and Tell me when are the app's own (its toggle, Settings ›
  // Notifications); the file carries and applies those, and a browser's file means the same wish there.
  const inApp = async () => {
    appNotify.probe({ isTauri: true, __TAURI_INTERNALS__: { invoke: async () => undefined } });
    await Promise.resolve(); await Promise.resolve();
    expect(appNotify.supported()).toBe(true);
  };
  it('in the desktop app, saves and applies the app\'s own notifications, not the browser\'s', async () => {
    await inApp();
    desktopNotifyPrefs.set({ on: true, finished: true, needsYou: false });
    soundPrefs.set({ finished: true, needsYou: false });
    const file = JSON.parse(exportSettings()) as { settings: Record<string, unknown> };
    expect(file.settings['background-notifications']).toBe('on');
    expect(file.settings['tell-when']).toEqual({ needsYou: false, finished: true });
    desktopNotifyPrefs.reset();
    expect(importSettings(JSON.stringify(file))).toMatchObject({ bad: false, notNow: [] });
    expect(desktopNotifyPrefs.get()).toMatchObject({ on: true, finished: true, needsYou: false });
  });
  it('in the desktop app, takes a browser\'s notifications as the same wish', async () => {
    await inApp();
    const from = (v: string) => JSON.stringify({ kind: 'agora-settings', version: 1, settings: { 'background-notifications': v } });
    expect(importSettings(from('named'))).toEqual({ bad: false, applied: 1, skipped: 0, notNow: [] });
    expect(desktopNotifyPrefs.get().on).toBe(true);
    expect(importSettings(from('off'))).toEqual({ bad: false, applied: 1, skipped: 0, notNow: [] });
    expect(desktopNotifyPrefs.get().on).toBe(false);
  });
  it('in a browser, takes the app\'s "on" as notifications without names, once the browser allows them', () => {
    const from = JSON.stringify({ kind: 'agora-settings', version: 1, settings: { 'background-notifications': 'on' } });
    expect(importSettings(from)).toEqual({ bad: false, applied: 0, skipped: 0, notNow: ['background-notifications'] });
    (globalThis as { Notification?: unknown }).Notification = { permission: 'granted' };
    try {
      expect(importSettings(from)).toEqual({ bad: false, applied: 1, skipped: 0, notNow: [] });
      expect(attentionPrefs.notify()).toBe('generic');
    } finally { delete (globalThis as { Notification?: unknown }).Notification; }
  });

  it('leaves out an unknown row or a value this version does not know, and applies the rest', () => {
    const text = JSON.stringify({ kind: 'agora-settings', version: 1, settings: { 'line-spacing': 1.5, 'idle-lock': 10, toString: 1, 'theme-sync': false, sounds: 'yes', 'remind-waiting': 5 } });
    expect(importSettings(text)).toEqual({ bad: false, applied: 2, skipped: 4, notNow: [] });
    expect(terminalPrefs().lineHeight).toBe(1);
    expect(idleMinutes()).toBe(10);
    expect(attentionPrefs.remind()).toBe(5);
  });

  it('applies nothing from a file that is not a settings file this version reads', () => {
    for (const text of ['', 'not json', '[]', 'null', JSON.stringify({ kind: 'agora-keys', version: 1, settings: {} }),
      JSON.stringify({ kind: 'agora-settings', version: 2, settings: { 'idle-lock': 10 } }), JSON.stringify({ kind: 'agora-settings', version: 1, settings: [] }),
      JSON.stringify({ kind: 'agora-settings', version: 1, settings: { 'idle-lock': 10 }, pad: 'x'.repeat(SETTINGS_FILE_MAX) })]) {
      expect(importSettings(text), text.slice(0, 40)).toEqual({ bad: true });
    }
    expect(idleMinutes()).toBe(0);
  });
});
