// @vitest-environment jsdom
// t-12188: a chip whose words are cut short carries its whole meaning in `data-tip`, and the kit's tooltip (Tip.tsx, the bubble the
// acts-without-asking sign drew first) shows it to a sighted person: on hover, on keyboard focus (and so on a tap, which focuses the chip),
// drawn over the page, closed by Esc and by blur. Before, nothing drew a chip's `data-tip` (only the rail's buttons draw theirs in CSS).
// Inside a button or tile (`nested`) a chip takes no focus and keeps the browser's tooltip. scripts/e2e-chip-tip.mjs checks the same in
// Chromium and WebKit.
import { act, type ReactElement } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import { AccountChip } from './AccountChip';
import { AsksLessChip } from './AllowAlways';
import { ConfinedChip } from './Confined';
import { ModelChip, SharedChip } from './ModelChip';
import { NoMailChip, WakesOnMailChip } from './NoMailChip';
import { RunsInsideChip } from './RunsInside';
import { UnreadChip } from './UnreadChip';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const bubble = () => document.querySelector<HTMLElement>('[data-tip-bubble]');

// Every chip that carries `data-tip`, as a list row or pane head shows it (not nested).
const CHIPS: [string, ReactElement][] = [
  ['runs inside', <RunsInsideChip agent={{ runsInside: { name: 'Claude Code' } as never }} />],
  ['account', <AccountChip agent={{ account: 'acct-1', machineId: 'm', kind: 'claude-code' }} />],
  ['model', <ModelChip agent={{ model: 'opus', effort: 'high', provider: 'anthropic' }} />],
  ['shared', <SharedChip agent={{ sharedItems: ['github'] }} />],
  ['unread', <UnreadChip agent={{ unreadMessages: 2 }} />],
  ['unread, a button', <UnreadChip agent={{ unreadMessages: 2 }} onOpen={() => {}} />],
  ['confined', <ConfinedChip agent={{ confinement: 'worktree', state: 'idle' }} />],
  ['asks less', <AsksLessChip agent={{ alwaysAllowed: ['Run npm test'] }} />],
  ['no mail', <NoMailChip agent={{ meshReach: { reach: 'none' } as never }} />],
  ['wakes on mail', <WakesOnMailChip agent={{ closed: true, meshReach: { reach: 'resume' } as never }} />],
];

describe('a chip with its meaning in data-tip', () => {
  it.each(CHIPS)('%s: draws its tooltip on keyboard focus, over the page, and closes it on Esc and on blur', (_name, chip) => {
    act(() => root.render(chip));
    const el = host.querySelector<HTMLElement>('[data-tip]');
    if (!el) return; // a fixture the chip does not show with: checked below, every chip must be found
    const text = el.dataset.tip!;
    expect(text.length).toBeGreaterThan(0);
    expect(el.tabIndex).toBe(0);
    expect(bubble()).toBeNull();
    act(() => el.focus());
    expect(bubble()?.textContent).toBe(text);
    expect(bubble()?.parentElement).toBe(document.body); // drawn over the page, outside any clipping row
    expect(bubble()?.getAttribute('aria-hidden')).toBe('true'); // its name already says it
    act(() => { document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })); });
    expect(bubble()).toBeNull();
    act(() => { el.blur(); el.focus(); });
    expect(bubble()).not.toBeNull();
    act(() => el.blur());
    expect(bubble()).toBeNull();
  });

  it('finds every chip of the list in its fixture', () => {
    const missing = CHIPS.filter(([, chip]) => {
      act(() => root.render(chip));
      return !host.querySelector('[data-tip]');
    }).map(([name]) => name);
    expect(missing).toEqual([]);
  });

  it('opens on hover and closes a moment after the pointer leaves, and stays while the pointer is on the tooltip', () => {
    act(() => root.render(<RunsInsideChip agent={{ runsInside: { name: 'Claude Code' } as never }} />));
    const el = host.querySelector<HTMLElement>('[data-runs-inside]')!;
    act(() => { el.dispatchEvent(pointer('pointerover', 'mouse')); });
    expect(bubble()?.textContent).toBe(el.dataset.tip);
    expect(bubble()?.textContent).toBe(el.getAttribute('aria-label')); // the chip's whole name, word for word
    vi.useFakeTimers();
    try {
      act(() => { el.dispatchEvent(pointer('pointerout', 'mouse')); });
      act(() => { bubble()!.dispatchEvent(new MouseEvent('mouseover', { bubbles: true })); });
      act(() => { vi.advanceTimersByTime(400); });
      expect(bubble()).not.toBeNull(); // the pointer went onto the tooltip
      act(() => { bubble()!.dispatchEvent(new MouseEvent('mouseout', { bubbles: true })); });
      act(() => { vi.advanceTimersByTime(400); });
      expect(bubble()).toBeNull();
    } finally {
      vi.useRealTimers();
    }
  });

  it('closes when the person presses anywhere else', () => {
    act(() => root.render(<ModelChip agent={{ model: 'opus', effort: 'high', provider: 'anthropic' }} />));
    const el = host.querySelector<HTMLElement>('[data-model-chip]')!;
    act(() => { el.dispatchEvent(pointer('pointerover', 'mouse')); });
    expect(bubble()).not.toBeNull();
    act(() => { document.body.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true })); });
    expect(bubble()).toBeNull();
  });

  it('inside a button or tile it takes no focus of its own, keeps the browser tooltip and draws no bubble', () => {
    act(() => root.render(<button type="button"><RunsInsideChip agent={{ runsInside: { name: 'Claude Code' } as never }} nested /></button>));
    const el = host.querySelector<HTMLElement>('[data-runs-inside]')!;
    expect(el.getAttribute('tabindex')).toBeNull();
    expect(el.hasAttribute('data-tip')).toBe(false);
    expect(el.getAttribute('title')).toBe(el.getAttribute('aria-label'));
    act(() => { el.dispatchEvent(pointer('pointerover', 'mouse')); });
    expect(bubble()).toBeNull();
  });

  it('says the chip\'s whole name in its bubble, as its accessible name does', () => {
    const named = CHIPS.map(([name, chip]) => {
      act(() => root.render(chip));
      const el = host.querySelector<HTMLElement>('[data-tip]')!;
      return [name, el.dataset.tip === el.getAttribute('aria-label')];
    });
    expect(named.filter(([, same]) => !same)).toEqual([]);
  });

  it('a tap shows it even where the browser does not focus the tapped chip', () => {
    act(() => root.render(<RunsInsideChip agent={{ runsInside: { name: 'Claude Code' } as never }} />));
    const el = host.querySelector<HTMLElement>('[data-runs-inside]')!;
    act(() => { el.dispatchEvent(pointer('pointerdown', 'touch')); el.dispatchEvent(new MouseEvent('click', { bubbles: true })); });
    expect(document.activeElement).not.toBe(el);
    expect(bubble()?.textContent).toBe(el.dataset.tip);
    act(() => { document.body.dispatchEvent(pointer('pointerdown', 'touch')); });
    expect(bubble()).toBeNull();
    // A mouse click is not a tap: hovering already shows it.
    act(() => { el.dispatchEvent(pointer('pointerdown', 'mouse')); el.dispatchEvent(new MouseEvent('click', { bubbles: true })); });
    expect(bubble()).toBeNull();
  });

  it('a chip that opens Team chat opens its tooltip on a mouse\'s hover, never on the touch that presses it', () => {
    const opened = vi.fn();
    act(() => root.render(<UnreadChip agent={{ unreadMessages: 2 }} onOpen={opened} />));
    const el = host.querySelector<HTMLElement>('button[data-tip]')!;
    act(() => { el.dispatchEvent(pointer('pointerover', 'touch')); });
    expect(bubble()).toBeNull();
    act(() => el.click());
    expect(opened).toHaveBeenCalledTimes(1);
    act(() => { el.dispatchEvent(pointer('pointerover', 'mouse')); });
    expect(bubble()).not.toBeNull();
  });
});

describe('the tooltip of a label in a bar', () => {
  // The phone's top bar holds taller buttons (Next) beside a chip: a bar marked `data-tip-below` puts the tooltip past its whole height,
  // not just under the chip (agent-272's S1: marked, not guessed from the markup). The red control is the same chip in an unmarked bar.
  const box = (top: number, height: number, left = 0, width = 100) => ({ top, bottom: top + height, left, right: left + width, width, height, x: left, y: top, toJSON: () => ({}) }) as DOMRect;
  const place = (marked: boolean) => {
    const spy = vi.spyOn(Element.prototype, 'getBoundingClientRect').mockImplementation(function (this: Element) {
      if (this.matches('[data-tip-bubble]')) return box(0, 40, 0, 120);
      if (this.matches('header')) return box(0, 56, 0, 390);
      return box(12, 20, 40, 30); // the chip: 12–32 px, inside a 56 px bar
    });
    try {
      act(() => root.render(<header {...(marked ? { 'data-tip-below': '' } : {})}><RunsInsideChip agent={{ runsInside: { name: 'Claude Code' } as never }} /></header>));
      act(() => host.querySelector<HTMLElement>('[data-runs-inside]')!.focus());
      return bubble()!.style.top;
    } finally {
      spy.mockRestore();
    }
  };
  it('opens below the whole marked bar, and right under the label in an unmarked one', () => {
    expect(place(true)).toBe('60px'); // the bar's bottom (56) + 4
    act(() => root.render(<></>));
    expect(place(false)).toBe('36px'); // the chip's bottom (32) + 4
  });
});

function pointer(type: string, pointerType: string): Event {
  return new PointerEvent(type, { bubbles: true, pointerType } as PointerEventInit);
}
