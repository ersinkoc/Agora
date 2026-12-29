// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import { LayoutMenu } from './LayoutMenu';
import { Menu } from './Menu';
import { workspaceOf } from './engine';
import { SAVED_KEY, savedLayouts } from './store';
import { MAX_LAYOUT_BYTES, defaultLayout, deserialiseLayout, emptyPane, serialiseLayout } from './tree';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
const proto = HTMLElement.prototype;
const saved = { rect: proto.getBoundingClientRect, ow: Object.getOwnPropertyDescriptor(proto, 'offsetWidth'), sh: Object.getOwnPropertyDescriptor(Element.prototype, 'scrollHeight') };
let buttonTop = 0;

beforeEach(() => {
  setLanguage('en');
  Object.defineProperty(window, 'innerWidth', { value: 390, configurable: true });
  Object.defineProperty(window, 'innerHeight', { value: 800, configurable: true });
  // jsdom has no layout: the trigger sits where the test says, the list is 224 by 200.
  proto.getBoundingClientRect = function (this: HTMLElement) {
    const top = this.tagName === 'BUTTON' && this.getAttribute('aria-haspopup') === 'menu' && !this.closest('[role=menu]') ? buttonTop : 0;
    return { left: 20, right: 100, top, bottom: top + 28, width: 80, height: 28, x: 20, y: top, toJSON() {} } as DOMRect;
  };
  Object.defineProperty(proto, 'offsetWidth', { value: 224, configurable: true });
  Object.defineProperty(Element.prototype, 'scrollHeight', { value: 200, configurable: true });
  host = document.createElement('div');
  host.style.overflow = 'hidden';
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  window.localStorage.clear();
  proto.getBoundingClientRect = saved.rect;
  if (saved.ow) Object.defineProperty(proto, 'offsetWidth', saved.ow); else delete (proto as { offsetWidth?: number }).offsetWidth;
  if (saved.sh) Object.defineProperty(Element.prototype, 'scrollHeight', saved.sh); else delete (Element.prototype as { scrollHeight?: number }).scrollHeight;
});

const items = [{ label: 'One' }, { label: 'Two' }, { label: 'Three' }];
const open = () => {
  act(() => root.render(<Menu label="Mode" items={items} align="start"><span>Mode</span></Menu>));
  act(() => { host.querySelector('button')?.click(); });
};

describe('Menu placement', () => {
  it('opens downward with room below, in a portal outside clipping ancestors', () => {
    buttonTop = 100;
    open();
    const menu = document.body.querySelector<HTMLElement>('[role=menu]');
    expect(menu).not.toBeNull();
    expect(host.contains(menu)).toBe(false);
    expect(menu?.style.position).toBe('fixed');
    expect(Number.parseFloat(menu?.style.top ?? '')).toBe(132);
  });
  it('opens upward when the trigger is at the bottom of the screen', () => {
    buttonTop = 760;
    open();
    const menu = document.body.querySelector<HTMLElement>('[role=menu]');
    const top = Number.parseFloat(menu?.style.top ?? '');
    expect(top + 200).toBeLessThanOrEqual(756); // its bottom edge is above the button
    expect(top).toBeGreaterThanOrEqual(0);
  });
  it.each([false, true])('lets Tab continue from the opener in document order (shift=%s)', (shiftKey) => {
    open();
    const event = new KeyboardEvent('keydown', { key: 'Tab', shiftKey, bubbles: true, cancelable: true });
    act(() => { document.activeElement?.dispatchEvent(event); });
    expect(document.body.querySelector('[role=menu]')).toBeNull();
    expect(event.defaultPrevented).toBe(false);
    // jsdom has no native Tab step. In a browser that step now starts at the button.
    expect(document.activeElement).toBe(host.querySelector('button'));
  });
  it('keeps the keyboard behaviour: first item focused, End, Escape closes and returns focus', () => {
    buttonTop = 760;
    open();
    expect(document.activeElement).toBe(document.body.querySelector('[role=menuitem]'));
    act(() => { document.activeElement?.dispatchEvent(new KeyboardEvent('keydown', { key: 'End', bubbles: true })); });
    expect(document.activeElement?.textContent).toBe('Three');
    act(() => { document.activeElement?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })); });
    expect(document.body.querySelector('[role=menu]')).toBeNull();
    expect(document.activeElement).toBe(host.querySelector('button'));
  });
});

describe('saved layout names', () => {
  it('makes stored layout names visible in the list', () => {
    const raw = 'Grü\u3164ße\u202e';
    window.localStorage.setItem(SAVED_KEY, JSON.stringify({ version: 1, items: [{ name: raw, layout: defaultLayout() }] }));
    act(() => root.render(<LayoutMenu ws={workspaceOf(defaultLayout())} dispatch={() => {}} agents={() => []} onReset={() => {}} narrow={false} />));
    act(() => { host.querySelector<HTMLButtonElement>('[aria-haspopup=menu]')?.click(); });
    const saved = [...document.body.querySelectorAll<HTMLButtonElement>('[role=menuitem]')].find((b) => b.textContent?.includes('Saved layouts'));
    expect(saved).toBeDefined();
    act(() => { saved?.click(); });
    const dialog = document.body.querySelector<HTMLElement>('[role=dialog]');
    expect(dialog).not.toBeNull();
    expect([...dialog?.textContent ?? ''].some((c) => ['\u3164', '\u202e'].includes(c))).toBe(false);
    expect(dialog?.textContent).toContain('Grü\\u{3164}ße\\u{202e}');
  });
  it('verifies stored layout labels while deleting by the raw identity', () => {
    const raw = 'İş\u2066\u0001';
    window.localStorage.setItem(SAVED_KEY, JSON.stringify({ version: 1, items: [{ name: raw, layout: defaultLayout() }] }));
    act(() => root.render(<LayoutMenu ws={workspaceOf(defaultLayout())} dispatch={() => {}} agents={() => []} onReset={() => {}} narrow={false} />));
    act(() => { host.querySelector<HTMLButtonElement>('[aria-haspopup=menu]')?.click(); });
    const saved = [...document.body.querySelectorAll<HTMLButtonElement>('[role=menuitem]')].find((b) => b.textContent?.includes('Saved layouts'));
    act(() => { saved?.click(); });
    const dialog = document.body.querySelector<HTMLElement>('[role=dialog]');
    expect(dialog?.textContent).toContain('İş\\u{2066}\\u{1}');
    const remove = [...dialog?.querySelectorAll<HTMLButtonElement>('button') ?? []].find((b) => b.getAttribute('aria-label')?.includes('İş\\u{2066}\\u{1}'));
    expect(remove).toBeDefined();
    act(() => { remove?.click(); });
    expect(savedLayouts(window.localStorage)).toEqual([]);
  });
});

describe('Layout import (t-832 F2310)', () => {
  const choose = (size: number) => {
    act(() => root.render(<LayoutMenu ws={workspaceOf(defaultLayout())} dispatch={() => {}} agents={() => []} onReset={() => {}} narrow={false} />));
    act(() => { host.querySelector<HTMLButtonElement>('[aria-haspopup=menu]')?.click(); });
    const find = (label: string) => [...document.body.querySelectorAll<HTMLButtonElement>('[role=menuitem]')].find((b) => b.textContent?.includes(label));
    act(() => { find('More')?.click(); });
    act(() => { find('Import')?.click(); });
    const input = document.body.querySelector<HTMLInputElement>('input[type=file]');
    const text = vi.fn(() => Promise.resolve(serialiseLayout(defaultLayout())));
    Object.defineProperty(input, 'files', { value: [{ size, name: 'layout.json', text }], configurable: true });
    act(() => { input?.dispatchEvent(new Event('change', { bubbles: true })); });
    return text;
  };
  it('reads a file up to the cap and refuses one over it before reading it, as the terminal client does', () => {
    expect(choose(MAX_LAYOUT_BYTES)).toHaveBeenCalledTimes(1);
    act(() => root.unmount());
    root = createRoot(host);
    const text = choose(512 * 1024 * 1024);
    expect(text).not.toHaveBeenCalled();
    expect(document.body.querySelector('[role=alert]')?.textContent).toBe('This file is too large to be a layout (at most 256 KB).');
  });
  it('refuses pasted text over the cap too', () => {
    expect(deserialiseLayout(' '.repeat(MAX_LAYOUT_BYTES + 1))).toEqual({ ok: false, error: 'too-big' });
    expect(deserialiseLayout(serialiseLayout(defaultLayout())).ok).toBe(true);
    // Counted in bytes: a text of multi-byte characters over the cap in bytes is refused although shorter in characters.
    expect(deserialiseLayout('é'.repeat(MAX_LAYOUT_BYTES / 2 + 1))).toEqual({ ok: false, error: 'too-big' });
  });
});

describe('the Layout menu zoom rows (t-3985)', () => {
  const rows = () => [...document.body.querySelectorAll<HTMLButtonElement>('[role=menuitem]')].map((b) => b.textContent ?? '');
  const open = () => {
    act(() => root.render(<LayoutMenu ws={workspaceOf(defaultLayout())} dispatch={() => {}} agents={() => []} onReset={() => {}} narrow={false} />));
    act(() => { host.querySelector<HTMLButtonElement>('[aria-haspopup=menu]')?.click(); });
  };
  afterEach(() => {
    delete (window as { isTauri?: boolean }).isTauri;
    delete (window as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__;
  });
  it('are not offered in a browser, which has its own zoom', () => {
    open();
    expect(rows().some((r) => r.includes('Zoom in') || r.includes('Actual size'))).toBe(false);
  });
  it('ask the desktop app for each step, under a Zoom heading', () => {
    const invoke = vi.fn(() => Promise.resolve());
    Object.assign(window, { isTauri: true, __TAURI_INTERNALS__: { invoke } });
    open();
    expect(document.body.textContent).toContain('Zoom');
    for (const [label, step] of [['Zoom in', 'in'], ['Zoom out', 'out'], ['Actual size', 'reset']] as const) {
      const row = [...document.body.querySelectorAll<HTMLButtonElement>('[role=menuitem]')].find((b) => b.textContent?.includes(label));
      expect(row, label).toBeDefined();
      act(() => { row?.click(); });
      expect(invoke).toHaveBeenLastCalledWith('page_zoom', { step });
      open();
    }
  });
});

describe('replacing a layout file in the import dialog', () => {
  const first = defaultLayout();
  const second = { ...first, root: emptyPane('replacement') };
  const open = () => {
    const dispatch = vi.fn();
    const menuItem = (key: string) => [...document.querySelectorAll<HTMLButtonElement>('[role=menuitem]')].find((item) => item.textContent?.trim() === t(key));
    act(() => root.render(<LayoutMenu ws={workspaceOf(first)} dispatch={dispatch} agents={() => []} onReset={() => {}} narrow={false} />));
    act(() => host.querySelector('button')!.click());
    act(() => menuItem('layout-more')!.click());
    act(() => menuItem('layout-import')!.click());
    return dispatch;
  };
  const pick = (read: () => Promise<string>) => {
    const input = document.querySelector<HTMLInputElement>('[role=dialog] input[type=file]')!;
    Object.defineProperty(input, 'files', { value: [{ size: 100, name: 'layout.json', text: read }], configurable: true });
    return act(async () => { input.dispatchEvent(new Event('change', { bubbles: true })); });
  };
  const submit = () => act(() => {
    [...document.querySelectorAll<HTMLButtonElement>('[role=dialog] button')].find((button) => button.textContent === t('layout-import-do'))!.click();
  });

  it('does not apply the previous file while its replacement is still reading', async () => {
    const dispatch = open();
    await pick(async () => serialiseLayout(first));
    let finish!: (contents: string) => void;
    const pending = new Promise<string>((resolve) => { finish = resolve; });
    await pick(() => pending);
    submit();
    expect(dispatch, 'Import must not apply the previous file during a replacement read').not.toHaveBeenCalled();
    await act(async () => { finish(serialiseLayout(second)); });
    submit();
    expect(dispatch).toHaveBeenCalledExactlyOnceWith({ type: 'replace', layout: second });
  });

  it('does not apply the previous file when its replacement could not be read', async () => {
    const dispatch = open();
    await pick(async () => serialiseLayout(first));
    await pick(async () => { throw new Error('File no longer readable'); });
    expect(document.querySelector('[role=dialog] [role=alert]')?.textContent).toBe(t('layout-error-json'));
    submit();
    expect(dispatch, 'Import must not apply the previous file after a replacement read failed').not.toHaveBeenCalled();
  });

  it('applies a successfully read file when there is no replacement', async () => {
    const dispatch = open();
    await pick(async () => serialiseLayout(first));
    submit();
    expect(dispatch).toHaveBeenCalledExactlyOnceWith({ type: 'replace', layout: first });
  });
});

describe('a menu said seen and a row cut short (ADR-0196, t-11453)', () => {
  it('says once that it opened, and a row with a title has its whole sentence as its tooltip and name', () => {
    const onOpen = vi.fn();
    const hostName = `${'a'.repeat(60)}.example.com`;
    const whole = `Builder wants to open ${hostName}`;
    act(() => root.render(<Menu label="More" onOpen={onOpen} items={[{ label: 'Builder', hint: hostName, hintFirst: true, title: whole, run: () => {} }, { label: 'Layout', run: () => {} }]}><span>⋯</span></Menu>));
    const trigger = host.querySelector<HTMLButtonElement>('button[aria-haspopup=menu]')!;
    act(() => trigger.click());
    expect(onOpen).toHaveBeenCalledTimes(1);
    const rows = [...document.querySelectorAll<HTMLButtonElement>('[role=menuitem]')];
    expect(rows[0]?.title).toBe(whole);
    expect(rows[0]?.getAttribute('aria-label')).toBe(whole);
    // The host is cut short before the name.
    expect(rows[0]?.querySelector('.text-muted')?.classList.contains('truncate')).toBe(true);
    expect(rows[1]?.hasAttribute('title') || rows[1]?.hasAttribute('aria-label')).toBe(false);
    // Closing says nothing.
    act(() => trigger.click());
    expect(onOpen).toHaveBeenCalledTimes(1);
  });
});

it('lets a target name wrap while ordinary labels keep their ellipsis', () => {
  const targets = [{ label: 'customer-services-integration-east', wrapLabel: true }, { label: 'Other' }];
  act(() => root.render(<Menu label="Move" items={targets}>Move</Menu>));
  act(() => host.querySelector('button')!.click());
  const rows = document.querySelectorAll('[role=menuitem]');
  expect(rows[0]?.querySelector('.wrap-anywhere')?.textContent).toBe(targets[0]!.label);
  expect(rows[1]?.querySelector('.truncate')?.textContent).toBe('Other');
});

describe('a list that changes while it is open', () => {
  const draw = (labels: string[], run = (_: string) => {}) => act(() => root.render(
    <Menu label="Mode" items={labels.map((label) => ({ label, run: () => run(label) }))} align="start"><span>Mode</span></Menu>));
  const press = (key: string) => act(() => { document.activeElement?.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true })); });
  const at = () => (document.activeElement as HTMLElement).dataset.label;

  it('keeps the focus on its row when another row comes above it', () => {
    draw(['Layout', 'Tools', 'Theme']);
    act(() => { host.querySelector('button')?.click(); });
    press('ArrowDown');
    expect(at()).toBe('Tools');
    draw(['Preview', 'Layout', 'Tools', 'Theme']);
    expect(at()).toBe('Tools');
    press('ArrowDown');
    expect(at()).toBe('Theme');
  });

  it('takes the focus itself when the focused row goes, so the arrows go on and Enter runs no other row', () => {
    const run = vi.fn();
    draw(['Layout', 'Tools', 'Theme'], run);
    act(() => { host.querySelector('button')?.click(); });
    press('ArrowDown');
    draw(['Layout', 'Theme'], run);
    expect(document.activeElement?.getAttribute('role')).toBe('menu');
    press('Enter');
    expect(run).not.toHaveBeenCalled();
    press('ArrowUp');
    expect(at()).toBe('Layout');
  });
});

describe('an open list keeps its rows where they are (t-16942)', () => {
  type Item = Parameters<typeof Menu>[0]['items'];
  const draw = (rows: Item) => act(() => root.render(<Menu label="Mode" items={rows} align="start"><span>Mode</span></Menu>));
  const open = () => act(() => { host.querySelector('button')?.click(); });
  const rows = () => [...document.body.querySelectorAll<HTMLButtonElement>('[role=menu] [data-label]')];
  const words = () => rows().map((r) => (r.disabled ? `(${r.dataset.label})` : r.dataset.label));
  const press = (key: string) => act(() => { document.activeElement?.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true })); });

  it('a row that comes waits for the next opening, one that goes stays greyed and does nothing', () => {
    const run = vi.fn();
    draw([{ label: 'Layout' }, { label: 'Tools', run }, { label: 'Theme' }]);
    open();
    draw([{ label: 'Preview' }, { label: 'Layout' }, { label: 'Theme' }]);
    expect(words()).toEqual(['Layout', '(Tools)', 'Theme']);
    act(() => { rows()[1]?.click(); });
    expect(run).not.toHaveBeenCalled();
    press('Escape');
    open();
    expect(words()).toEqual(['Preview', 'Layout', 'Theme']);
  });

  it('what a row says and does stays the newest, a count in its label too', () => {
    const old = vi.fn();
    const now = vi.fn();
    draw([{ id: 'waiting', label: '2 waiting', run: old }, { label: 'Breaks', checked: false }]);
    open();
    draw([{ id: 'waiting', label: '3 waiting', run: now }, { label: 'Breaks', checked: true }]);
    expect(words()).toEqual(['3 waiting', 'Breaks']);
    expect(rows()[1]?.getAttribute('aria-checked')).toBe('true');
    act(() => { rows()[0]?.click(); });
    expect(old).not.toHaveBeenCalled();
    expect(now).toHaveBeenCalledTimes(1);
  });

  it('a list that opened empty, or with rows on their way, fills in', () => {
    draw([]);
    open();
    draw([{ label: 'One' }]);
    expect(words()).toEqual(['One']);
    press('Escape');
    draw([{ label: 'Loading…', disabled: true, pending: true }, { label: 'Elsewhere' }]);
    open();
    draw([{ label: 'claude' }, { label: 'codex' }, { label: 'Elsewhere' }]);
    expect(words()).toEqual(['claude', 'codex', 'Elsewhere']);
    // Filled, it stands.
    draw([{ label: 'new' }, { label: 'claude' }, { label: 'codex' }, { label: 'Elsewhere' }]);
    expect(words()).toEqual(['claude', 'codex', 'Elsewhere']);
  });

  it('a level below fills in, stands, and greys whole when its row goes', () => {
    const kinds = (items: { label: string; disabled?: boolean; pending?: boolean }[]) => [{ label: 'Start on' , items }, { label: 'Other' }];
    draw(kinds([{ label: 'Loading…', disabled: true, pending: true }]));
    open();
    press('ArrowRight');
    expect(words()).toEqual(['(Loading…)']);
    draw(kinds([{ label: 'claude' }, { label: 'codex' }]));
    expect(words()).toEqual(['claude', 'codex']);
    draw(kinds([{ label: 'agy' }, { label: 'claude' }, { label: 'codex' }]));
    expect(words()).toEqual(['claude', 'codex']);
    draw([{ label: 'Other' }]);
    expect(words()).toEqual(['(claude)', '(codex)']);
    press('Escape');
    expect(words()).toEqual(['Other']);
  });

  it('the arrows go on from a row that was greyed under the focus', () => {
    draw([{ label: 'One' }, { label: 'Two' }, { label: 'Three' }, { label: 'Four' }]);
    open();
    press('ArrowDown');
    draw([{ label: 'One' }, { label: 'Three' }, { label: 'Four' }]);
    expect(document.activeElement?.getAttribute('role')).toBe('menu');
    press('ArrowDown');
    expect((document.activeElement as HTMLElement).dataset.label).toBe('Three');
    press('ArrowUp');
    expect((document.activeElement as HTMLElement).dataset.label).toBe('One');
  });
});
