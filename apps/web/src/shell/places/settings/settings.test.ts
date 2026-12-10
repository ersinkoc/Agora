import { describe, expect, it } from 'vitest';
import { SETTINGS_GROUPS, SETTINGS_SECTIONS, firstSection, settingsTarget, shownGroups } from './sections';
import { chosenSection } from './index';

const ALL = { hub: true, agents: true, shared: true };
const NONE = { hub: false, agents: false, shared: false };

describe('settings sections', () => {
  it('are the regroup’s sections and About and updates (t-5516 step 8) in four groups, each once', () => {
    expect(SETTINGS_GROUPS.map((g) => g.sections.length)).toEqual([4, 4, 2, 2]);
    const ids = SETTINGS_SECTIONS.map((s) => s.id);
    expect(new Set(ids).size).toBe(12);
    expect(ids).toEqual(['appearance', 'notifications', 'terminal', 'keyboard', 'agents', 'helpers', 'shared', 'plugins', 'sign-in', 'devices', 'about', 'advanced']);
  });

  it('leave out what this window cannot offer, and a group left empty', () => {
    const groups = shownGroups(NONE);
    expect(groups.map((g) => g.labelKey)).toEqual(['shell-settings-group-window', 'shell-settings-group-agents', undefined]);
    expect(groups.flatMap((g) => g.sections.map((s) => s.id))).not.toContain('sign-in');
    expect(groups[1]?.sections.map((s) => s.id)).toEqual(['helpers', 'plugins']);
    expect(shownGroups(ALL).flatMap((g) => g.sections)).toHaveLength(12);
  });

  it('land every old anchor on its new section, and Machines on its place', () => {
    const old: Record<string, string> = {
      device: 'devices', devices: 'devices', appearance: 'appearance', shared: 'shared', keyboard: 'keyboard', agents: 'agents',
      notifications: 'notifications', sounds: 'notifications', 'app-notifications': 'notifications',
      passkeys: 'sign-in', lock: 'sign-in', sessions: 'sign-in', helper: 'helpers',
    };
    for (const [from, to] of Object.entries(old)) expect(settingsTarget(from)).toEqual({ section: to });
    expect(settingsTarget('machines')).toEqual({ place: 'machines' });
    expect(settingsTarget('toString')).toBeUndefined();
    expect(settingsTarget('nope')).toBeUndefined();
    expect(settingsTarget(undefined)).toBeUndefined();
  });

  it('show the chosen section while it applies, else the first one', () => {
    expect(firstSection(NONE)).toBe('appearance');
    expect(chosenSection('passkeys', ALL)).toBe('sign-in');
    expect(chosenSection('sign-in', NONE)).toBe('appearance');
    expect(chosenSection(undefined, ALL)).toBe('appearance');
  });
});
