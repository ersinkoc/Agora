// @vitest-environment jsdom
// t-3977, the one menu (docs/ux/shell-chrome.md "The one menu"): a row may carry an icon, a command whose key the person has now is
// shown at its right, a reason when it is disabled, the danger colour, and a heading above it; a letter typed moves to the next row
// starting with it. All of it optional, so a menu that sets none of these looks as before.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import { EMPTY_FILE } from '../keys/file';
import { keyStore } from '../keys/store';
import { Menu, type MenuItem } from './Menu';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;

beforeEach(() => {
  setLanguage('en');
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  keyStore.set(EMPTY_FILE);
  window.localStorage.clear();
  vi.unstubAllGlobals();
});

const open = (items: MenuItem[]) => {
  act(() => root.render(<Menu label="Things" items={items}><span>Things</span></Menu>));
  act(() => { host.querySelector('button')?.click(); });
  return document.body.querySelector<HTMLElement>('[role=menu]') as HTMLElement;
};
const row = (menu: HTMLElement, label: string) => [...menu.querySelectorAll<HTMLElement>('[role^=menuitem]')].find((b) => b.dataset.label === label) as HTMLElement;
const key = (el: Element, k: string) => act(() => { el.dispatchEvent(new KeyboardEvent('keydown', { key: k, bubbles: true })); });

describe('the one menu\'s rows (t-3977)', () => {
  // t-11872 (t-11453, agent-272's read): a name written right to left (an agent's, a machine's) takes its own direction in its row and
  // cannot reorder what is around it: the label, the hint, the reason and the heading are each isolated, kit-wide.
  it('isolates a row\'s label, hint, reason and heading in their own <bdi>', () => {
    const menu = open([{ label: 'מכונה (2)', hint: 'example.com', heading: 'סוכנים' }, { label: 'Off', disabled: true, why: 'אין חיבור' }]);
    const first = row(menu, 'מכונה (2)');
    expect([...first.querySelectorAll('bdi')].map((b) => b.textContent)).toEqual(['מכונה (2)', 'example.com']);
    expect(menu.querySelector('[data-menu-heading] bdi')?.textContent).toBe('סוכנים');
    expect(row(menu, 'Off').querySelector('[id$="-why"] bdi')?.textContent).toBe('אין חיבור');
  });

  it('draws a row\'s icon in a first column that rows without one keep empty, so the labels line up', () => {
    const menu = open([{ label: 'Terminal', icon: 'terminal' }, { label: 'Plain' }]);
    const cols = [...menu.querySelectorAll('[data-menu-icon]')];
    expect(cols).toHaveLength(2);
    expect(cols[0]?.querySelector('svg')).not.toBeNull();
    expect(cols[1]?.querySelector('svg')).toBeNull();
  });

  it('keeps today\'s rows when no row has an icon or a check', () => {
    const menu = open([{ label: 'One' }, { label: 'Two' }]);
    expect(menu.querySelector('[data-menu-icon]')).toBeNull();
  });

  it('marks a chosen option with a check in the icon column', () => {
    const menu = open([{ label: 'On', checked: true }, { label: 'Off', checked: false }]);
    expect(row(menu, 'On').querySelector('[data-menu-icon] svg')).not.toBeNull();
    expect(row(menu, 'Off').querySelector('[data-menu-icon] svg')).toBeNull();
    expect(row(menu, 'On').getAttribute('aria-checked')).toBe('true');
  });

  it('shows the key the person has now for a row\'s command, and none for a command without one', () => {
    let menu = open([{ label: 'Reopen', command: 'layout.reopen' }, { label: 'Lock', command: 'window.lock' }]);
    expect(row(menu, 'Reopen').querySelector('kbd')?.textContent).toMatch(/T$/);
    expect(row(menu, 'Reopen').getAttribute('aria-keyshortcuts')).toBe('Control+Shift+T');
    expect(row(menu, 'Lock').querySelector('kbd')).toBeNull();
    act(() => { (document.activeElement as HTMLElement | null)?.blur(); });
    key(menu, 'Escape');
    keyStore.set({ entries: [{ command: 'layout.reopen', keys: ['alt+r'] }] });
    menu = open([{ label: 'Reopen', command: 'layout.reopen' }]);
    expect(row(menu, 'Reopen').querySelector('kbd')?.textContent).toMatch(/R$/);
  });

  it('says why a row is disabled, under its label and as its description', () => {
    const menu = open([{ label: 'Maximize', disabled: true, why: 'No pane has the focus' }, { label: 'Reset' }]);
    const r = row(menu, 'Maximize');
    expect(r.hasAttribute('disabled')).toBe(true);
    const id = r.getAttribute('aria-describedby');
    expect(id).toBeTruthy();
    expect(document.getElementById(id as string)?.textContent).toBe('No pane has the focus');
    expect(r.textContent).toContain('No pane has the focus');
  });

  it('marks a danger row and draws a heading above a row', () => {
    const menu = open([{ label: 'One pane', heading: 'Presets' }, { label: 'Reset layout', danger: true, divider: true }]);
    expect(row(menu, 'Reset layout').hasAttribute('data-danger')).toBe(true);
    expect(row(menu, 'One pane').hasAttribute('data-danger')).toBe(false);
    const head = menu.querySelector('[data-menu-heading]');
    expect(head?.textContent).toBe('Presets');
    expect(head?.compareDocumentPosition(row(menu, 'One pane')) ?? 0).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
  });

  it('moves to the next enabled row starting with a typed letter, and round again', () => {
    const menu = open([{ label: 'Save' }, { label: 'Split right' }, { label: 'Split down', disabled: true }, { label: 'Reset' }, { label: 'Sounds' }]);
    expect(document.activeElement).toBe(row(menu, 'Save'));
    key(document.activeElement as Element, 's');
    expect(document.activeElement).toBe(row(menu, 'Split right'));
    key(document.activeElement as Element, 'S');
    expect(document.activeElement).toBe(row(menu, 'Sounds'));
    key(document.activeElement as Element, 's');
    expect(document.activeElement).toBe(row(menu, 'Save'));
    key(document.activeElement as Element, 'r');
    expect(document.activeElement).toBe(row(menu, 'Reset'));
    key(document.activeElement as Element, 'x');
    expect(document.activeElement).toBe(row(menu, 'Reset'));
  });
  it('is a sheet from the bottom on a phone, with its title, a dimmed screen behind that closes it, and the same rows', () => {
    vi.stubGlobal('matchMedia', (q: string) => ({ matches: q.includes('699px'), media: q, addEventListener() {}, removeEventListener() {} }));
    const menu = open([{ label: 'Rename', icon: 'pencil' }, { label: 'Close agent', icon: 'close', danger: true, divider: true }]);
    expect(menu.hasAttribute('data-menu-sheet')).toBe(true);
    expect(menu.querySelector('[data-menu-sheet-title]')?.textContent).toBe('Things');
    expect(menu.style.top).toBe('');
    expect(row(menu, 'Close agent').hasAttribute('data-danger')).toBe(true);
    const scrim = document.body.querySelector<HTMLElement>('[data-menu-scrim]');
    expect(scrim).not.toBeNull();
    act(() => { scrim?.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true })); });
    expect(document.body.querySelector('[role=menu]')).toBeNull();
    expect(document.body.querySelector('[data-menu-scrim]')).toBeNull();
  });

  it('stays a list beside its button on a wider window', () => {
    vi.stubGlobal('matchMedia', (q: string) => ({ matches: false, media: q, addEventListener() {}, removeEventListener() {} }));
    const menu = open([{ label: 'Rename' }]);
    expect(menu.hasAttribute('data-menu-sheet')).toBe(false);
    expect(document.body.querySelector('[data-menu-scrim]')).toBeNull();
  });
});
