import { readFileSync } from 'node:fs';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import { setLanguage } from '../i18n';
import { demoAgents } from '../fixtures';
import { Icon } from './Icon';
import { Inspector } from './Inspector';
import { badgeText, loadRailTab, railItems, resolveTab, saveRailTab } from './rail';
import { commandById } from '../keys/commands';
import { EMPTY_FILE, keymap } from '../keys/file';
import { createDispatcher } from '../keys/registry';
import { bindingLabel, parseBinding } from '../keys/strokes';
// The keys are shown as on Linux and Windows whatever system runs the test (a Mac shows its own symbols).
vi.mock('../keys/strokes', async (original) => ({ ...(await original<typeof import('../keys/strokes')>()), IS_MAC: false }));

beforeEach(() => setLanguage('en'));

describe('the right panel rail', () => {
  it('keeps only Needs you and Clipboard, each on its own key', () => {
    expect(railItems(2).map((x) => [x.id, x.slot])).toEqual([['needs', 1], ['clipboard', 2]]);
    expect(railItems(2)[0]).toMatchObject({ badge: 2, alert: true });
    expect(bindingLabel(parseBinding(commandById('side.place-2')?.keys[0]) ?? [], false)).toBe('Alt+Shift+2');
    // A subject saved from the old six that the shell no longer offers opens Needs you.
    for (const gone of ['changes', 'board', 'messages', 'usage'] as const) expect(resolveTab(gone, railItems(2))).toBe('needs');
    expect(resolveTab('clipboard', railItems(2))).toBe('clipboard');
  });
  it('carries the counts as badges and marks only Needs you as an alert', () => {
    const items = railItems(2);
    expect(items.map((x) => x.badge)).toEqual([2, undefined]);
    expect(items.filter((x) => x.alert).map((x) => x.id)).toEqual(['needs']);
  });
  it('caps a long count', () => {
    expect(badgeText(7)).toBe('7');
    expect(badgeText(99)).toBe('99');
    expect(badgeText(100)).toBe('99+');
  });
  it('opens the subject at Alt+Shift+digit (its place in the rail) and ignores every other combination', () => {
    // The keys are the side panel's commands now (docs/ux/keybindings.md); the defaults are the old shortcuts, matched by the key's place.
    const ran: string[] = [];
    const d = createDispatcher({ map: () => keymap(EMPTY_FILE), mac: false, available: () => true, run: (id) => { ran.push(id); return true; } });
    const key = (o: object) => ({ key: '@', altKey: true, shiftKey: true, ctrlKey: false, metaKey: false, code: 'Digit2', ...o });
    d.handle(key({}), 'other');
    d.handle(key({ code: 'Digit0', key: ')' }), 'other');
    d.handle(key({ shiftKey: false, key: '2' }), 'other'); // Alt+digit picks a tab of the pane group
    d.handle(key({ ctrlKey: true }), 'other');
    expect(ran).toEqual(['side.place-2', 'pane.tab-2']);
    expect(bindingLabel(parseBinding(commandById('side.place-1')?.keys[0]) ?? [], false)).toBe('Alt+Shift+1');
  });
  it('falls back to Needs you when the remembered subject is gone', () => {
    expect(resolveTab('usage', railItems(2))).toBe('needs');
    expect(resolveTab('board', railItems(2))).toBe('needs');
    expect(resolveTab('changes', railItems(2))).toBe('needs');
    expect(resolveTab(undefined, railItems(2))).toBe('needs');
  });
  it('remembers the subject and survives storage that throws', () => {
    const kept: Record<string, string> = {};
    saveRailTab('changes', { setItem: (k, v) => { kept[k] = v; } });
    expect(loadRailTab({ getItem: (k) => kept[k] ?? null })).toBe('changes');
    expect(loadRailTab({ getItem: () => 'nonsense' })).toBeUndefined();
    expect(loadRailTab({ getItem: () => 'clipboard' })).toBe('clipboard');
    expect(() => saveRailTab('usage', { setItem: () => { throw new Error('quota'); } })).not.toThrow();
    expect(loadRailTab({ getItem: () => { throw new Error('blocked'); } })).toBeUndefined();
  });
});

describe('Inspector', () => {
  const draw = (open: boolean) => renderToStaticMarkup(<Inspector attention={demoAgents.filter((a) => a.state === 'needs-you')} approvals={[]} changed={[]} boards={[]} messages={[]} projects={[]}
    onOpen={() => {}} onResolve={() => {}} open={open} onOpenChange={() => {}} tab="needs" onTab={() => {}} />);
  it('draws the rail as a vertical tab list with names and shortcuts, with the panel only while open', () => {
    const closed = draw(false);
    expect(closed).toContain('aria-orientation="vertical"');
    expect(closed).toContain('aria-label="Needs you, 1"');
    expect(closed).toContain('aria-keyshortcuts="Alt+Shift+1"');
    expect(closed).toContain('data-tip="Needs you (1) · Alt+Shift+1"');
    expect(closed).not.toContain('id="inspector-panel"');
    expect(draw(true)).toContain('id="inspector-panel"');
  });
  it('draws a horizontal tab row only while open', () => {
    expect(draw(true)).toContain('aria-orientation="horizontal"');
    expect(draw(true)).not.toContain('aria-orientation="vertical"');
  });
  it('shows Usage as bars, never as money', () => {
    expect(railItems(0).some((item) => item.id === 'usage')).toBe(false);
    // The icon set has no coin or dollar glyph left to pick by mistake, and no rail item uses one.
    expect(renderToStaticMarkup(<Icon name="gauge" />)).toContain('M13 17V5'); // Lucide chart-column: three bars on an axis
    expect(Object.keys(railItems(1)).length).toBeGreaterThan(0);
    expect(railItems(1).map((x) => x.icon as string)).not.toContain('coin');
  });
  it('does not draw the open subject\'s tip over its own panel (it hid the values at the end of a row)', () => {
    const css = readFileSync('src/design/app.css', 'utf8');
    expect(css).toMatch(/\.rail__btn\[aria-selected='true'\]::after \{ @apply hidden; \}/);
  });
});
