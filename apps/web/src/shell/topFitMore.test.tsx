// @vitest-environment jsdom
// The 0.3.60 freeze, mac/agent-67's finding on bed59fab1: while the hub is down the link flips connecting ↔ offline about every 1.4 s
// (each retry). More's "Retry now" row came and went with it, the rows below it remounted, and focus fell out of the open menu (Escape and
// the arrows did nothing). Since t-5390 neither the top bar nor More offers Retry (the offline banners do), and More's rows and its focus
// still stay through a flip.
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

// jsdom lays nothing out: the end group gets a room and its items widths, so topFit.ts folds. Every item 40, no gap: More (always there,
// t-4268) is 40 at every level: offline, levels 0 and 1 need 120 (no Retry to fold since t-5390, and Tools and the theme are More's rows
// since ADR-0024 Amendment D move 3), so a room under 120 takes level 2.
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
    return this.parentElement?.classList.contains('shell-top__end') ? 40 : 0;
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
  terminalFor={() => demoSource('x')} onOpen={() => {}} link={link} onRetry={() => {}} />));
const fold = () => host.querySelector<HTMLElement>('header.shell-top')?.dataset.fold ?? '0';
const more = () => host.querySelector<HTMLButtonElement>('.shell-top__more button') as HTMLButtonElement;
const rows = () => [...document.querySelectorAll<HTMLButtonElement>('[role=menu] [role^=menuitem]')];
const open = () => act(() => { more().click(); });

describe('More while the link is down (0.3.60 freeze)', () => {
  it('keeps its rows and the focus through a connecting ↔ offline flip, and Escape still closes it', () => {
    room = 150;
    draw('offline');
    draw('offline');
    expect(fold()).toBe('0');
    open();
    const before = rows();
    expect(before.map((r) => r.textContent)).toEqual([t('layout-menu'), t('layout-tools'), t('theme-chooser-open')]);
    const focused = document.activeElement;
    expect(before).toContain(focused);
    draw('connecting');
    expect(fold()).toBe('0');
    expect(rows()).toEqual(before);
    expect(document.activeElement).toBe(focused);
    draw('offline');
    expect(rows()).toEqual(before);
    expect(document.activeElement).toBe(focused);
    act(() => { (focused as HTMLElement).dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })); });
    expect(rows()).toEqual([]);
  });

  // t-4268: More is always there, with Layout (and Preview when there is one). ADR-0024 Amendment D move 3: Tools and the theme are its
  // rows at every width (before: the top bar's Tools ▾ and theme button, which joined More only once the bar folded them).
  it('holds Layout, Tools and the theme folded or not', () => {
    room = 1000;
    draw('live');
    draw('live');
    expect(fold()).toBe('0');
    open();
    expect(rows().map((r) => r.textContent)).toEqual([t('layout-menu'), t('layout-tools'), t('theme-chooser-open')]);
    act(() => { more().click(); });
    // A narrower window: jsdom has no ResizeObserver and the bar measures only when its group changed (agent-113's N3), so draw anew.
    // Live, the group holds More and the sidebar switch (80): a room of 50 folds it all the way.
    act(() => root.unmount());
    root = createRoot(host);
    room = 50;
    draw('live');
    draw('live');
    expect(fold()).toBe('2');
    open();
    expect(rows().map((r) => r.textContent)).toEqual([t('layout-menu'), t('layout-tools'), t('theme-chooser-open')]);
    act(() => { rows().find((r) => r.textContent === t('theme-chooser-open'))?.click(); });
    expect(document.querySelector('[data-theme-chooser]')?.textContent).toContain(t('theme-chooser-title'));
  });

  // t-5390: Retry is offered once, in the offline banner; the bar keeps only the state word, at every fold.
  it('offers no Retry in the bar or in More at any fold while the link is down', () => {
    for (const [width, level] of [[1000, '0'], [150, '0'], [100, '2']] as const) {
      act(() => root.unmount());
      root = createRoot(host);
      room = width;
      draw('offline');
      draw('offline');
      expect(fold()).toBe(level);
      const header = host.querySelector('header.shell-top') as HTMLElement;
      expect(header.querySelector('[data-link-state=offline]')).not.toBeNull();
      expect([...header.querySelectorAll('button')].map((b) => b.textContent)).not.toContain(t('link-retry'));
      expect(header.querySelector('.shell-top__drop')).toBeNull();
      open();
      expect(rows().map((r) => r.textContent)).not.toContain(t('link-retry'));
      act(() => { more().click(); });
    }
  });

  // white/agent-85's WebView2 check at 150 % (t-4268): when step 1 does not fit either, the chip becomes a dot. Its word stays in the
  // page (squeezed by shell.css, so topFit.ts can read its width).
  it('makes the chip a dot when even step 1 does not fit', () => {
    room = 100;
    draw('offline');
    draw('offline');
    expect(fold()).toBe('2');
    const chip = host.querySelector('[data-link-state=offline]') as HTMLElement;
    expect(chip.querySelector('.shell-top__dot')).not.toBeNull();
    expect(chip.querySelector('.shell-top__label')?.textContent).toBe(t('shell-link-offline'));
    expect(chip.title).toBe(t('link-offline'));
  });
});
