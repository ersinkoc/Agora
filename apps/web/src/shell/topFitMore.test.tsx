// @vitest-environment jsdom
// The 0.3.60 freeze, mac/agent-67's finding on bed59fab1: while the hub is down the link flips connecting ↔ offline about every 1.4 s
// (each retry). More's "Retry now" row came and went with it, the rows below it remounted, and focus fell out of the open menu (Escape and
// the arrows did nothing). Now the row is there only when the bar folded Retry away (fold level 2), it stays through a flip (also while
// connecting, and never disabled: WebKit takes the focus off a row that turns disabled, which jsdom does not), and the fold itself does
// not open again because Retry is gone for a moment.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { AgentTileModel } from '../model';
import { forgetLoaded } from '../layout/store';
import { demoSource } from '../terminal/source';
import { Console } from '../components/Console';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
vi.mock('../terminal/TerminalView', () => ({ TerminalView: () => null }));

const agent: AgentTileModel = { id: 'n1/a', name: 'claude · a', accent: 'var(--agent-teal)', kind: 'claude', machine: 'laptop', machineId: 'n1', workspace: 'w', state: 'working', preview: '', terminal: true };

// jsdom lays nothing out: the end group gets a room and its items widths, so topFit.ts folds. The wide part 400, every other item 40, no
// gap: level 0 needs 520 offline, level 1 160 (with Retry), level 2 120, and level 1 without Retry 120 (+24 to open again = 144).
let room = 0;
const saved = { client: Object.getOwnPropertyDescriptor(HTMLElement.prototype, 'clientWidth'), scroll: Object.getOwnPropertyDescriptor(Element.prototype, 'scrollWidth') };
let host: HTMLElement;
let root: Root;
beforeEach(() => {
  setLanguage('en');
  vi.useFakeTimers();
  localStorage.clear();
  localStorage.setItem('agora.shell.place', 'agents');
  Object.defineProperty(HTMLElement.prototype, 'clientWidth', { configurable: true, get(this: HTMLElement) { return this.classList.contains('shell-top__end') ? room : 0; } });
  Object.defineProperty(Element.prototype, 'scrollWidth', { configurable: true, get(this: Element) {
    return this.parentElement?.classList.contains('shell-top__end') ? (this.classList.contains('shell-top__wide') ? 400 : 40) : 0;
  } });
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  document.body.replaceChildren();
  forgetLoaded();
  localStorage.clear();
  vi.useRealTimers();
  if (saved.client) Object.defineProperty(HTMLElement.prototype, 'clientWidth', saved.client);
  if (saved.scroll) Object.defineProperty(Element.prototype, 'scrollWidth', saved.scroll);
});

const draw = (link: 'live' | 'offline' | 'connecting') => act(() => root.render(<Console agents={[agent]} machines={[]} approvals={[]} messages={[]}
  terminalFor={() => demoSource('x')} onOpen={() => {}} link={link} onRetry={() => {}} shell />));
const fold = () => host.querySelector<HTMLElement>('header.shell-top')?.dataset.fold ?? '0';
const more = () => host.querySelector<HTMLButtonElement>('.shell-top__more button') as HTMLButtonElement;
const rows = () => [...document.querySelectorAll<HTMLButtonElement>('[role=menu] [role^=menuitem]')];
const open = () => act(() => { more().click(); });

describe('More while the link is down (0.3.60 freeze)', () => {
  it('keeps its rows and the focus through a connecting ↔ offline flip, and Escape still closes it', () => {
    room = 150;
    draw('offline');
    draw('offline');
    expect(fold()).toBe('2');
    open();
    const before = rows();
    expect(before[0]?.textContent).toBe(t('link-retry'));
    expect(before[0]?.disabled).toBe(false);
    const focused = document.activeElement;
    expect(before).toContain(focused);
    draw('connecting');
    expect(fold()).toBe('2');
    expect(rows()).toEqual(before);
    expect(rows()[0]?.disabled).toBe(false);
    expect(document.activeElement).toBe(focused);
    draw('offline');
    expect(rows()).toEqual(before);
    expect(rows()[0]?.disabled).toBe(false);
    expect(document.activeElement).toBe(focused);
    act(() => { (focused as HTMLElement).dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })); });
    expect(rows()).toEqual([]);
  });

  it('has no Retry row while the bar still shows Retry (fold level 1), nor online', () => {
    room = 200;
    draw('offline');
    draw('offline');
    expect(fold()).toBe('1');
    expect(host.querySelector('.shell-top__drop')?.textContent).toBe(t('link-retry'));
    open();
    expect(rows().map((r) => r.textContent)).not.toContain(t('link-retry'));
    act(() => { more().click(); });
    draw('live');
    open();
    expect(rows().map((r) => r.textContent)).not.toContain(t('link-retry'));
  });
});
