// @vitest-environment jsdom
// t-12188: a chip whose words are cut short carries its whole meaning in `data-tip`, and the kit's tooltip (Tip.tsx, the bubble the
// acts-without-asking sign drew first) shows it to a sighted person: on hover, on keyboard focus (and so on a tap, which focuses the chip),
// drawn over the page, closed by Esc and by blur. Before, nothing drew a chip's `data-tip` (only the rail's buttons draw theirs in CSS).
// Inside a button or tile (`nested`) a chip takes no focus and keeps the browser's tooltip. scripts/e2e-chip-tip.mjs checks the same in
// Chromium and WebKit.
import { act, type ReactElement } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import * as Dialog from '@radix-ui/react-dialog';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import { MenuList } from '../layout/Menu';
import { AccountChip } from './AccountChip';
import { AgentSheet } from './AgentSheet';
import { AsksLessChip } from './AllowAlways';
import { ConfinedChip } from './Confined';
import { Popover } from './kit/Popover';
import { Tooltip } from './kit/Tooltip';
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

  it('uses the first Esc for a chip tooltip and the next for its dialog', () => {
    const change = vi.fn();
    act(() => root.render(
      <Dialog.Root open onOpenChange={change}>
        <Dialog.Content>
          <Dialog.Title>Details</Dialog.Title>
          <Dialog.Description>Chip details</Dialog.Description>
          {CHIPS[0]![1]}
        </Dialog.Content>
      </Dialog.Root>,
    ));
    const chip = host.querySelector<HTMLElement>('[data-tip]')!;
    act(() => chip.focus());
    expect(bubble()).not.toBeNull();
    const escape = () => chip.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }));
    act(() => { escape(); });
    expect(bubble()).toBeNull();
    expect(change).not.toHaveBeenCalled();
    act(() => { escape(); });
    expect(change).toHaveBeenCalledWith(false);
  });

  it('shows the hovered chip alone and restores the tooltip of the still-focused chip on leave', () => {
    act(() => root.render(<>{CHIPS.slice(0, 3).map(([name, chip]) => <div key={name}>{chip}</div>)}</>));
    const chips = host.querySelectorAll<HTMLElement>('[data-tip]');
    expect(chips).toHaveLength(3);
    const first = chips.item(0);
    const second = chips.item(1);
    const third = chips.item(2);
    const tips = () => Array.from(document.querySelectorAll('[data-tip-bubble]'), (el) => el.textContent);
    vi.useFakeTimers();
    try {
      act(() => first.focus());
      expect(tips()).toEqual([first.dataset.tip]);
      act(() => { second.dispatchEvent(pointer('pointerover', 'mouse')); });
      expect(tips()).toEqual([second.dataset.tip]);
      act(() => {
        second.dispatchEvent(pointer('pointerout', 'mouse'));
        third.dispatchEvent(pointer('pointerover', 'mouse'));
        vi.advanceTimersByTime(400);
      });
      expect(tips()).toEqual([third.dataset.tip]);
      act(() => {
        third.dispatchEvent(pointer('pointerout', 'mouse'));
        vi.advanceTimersByTime(400);
      });
      expect(document.activeElement).toBe(first);
      expect(tips()).toEqual([first.dataset.tip]);
      act(() => { second.dispatchEvent(pointer('pointerover', 'mouse')); });
      act(() => { first.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })); });
      expect(tips()).toEqual([]);
    } finally {
      vi.useRealTimers();
    }
  });

  const over = (el: Element) => act(() => { el.dispatchEvent(pointer('pointerover', 'mouse')); });
  // The key as the browser sends it, from the focused element; whether it went on to the page (a terminal, a dialog, a menu).
  const escape = (init: KeyboardEventInit = {}) => {
    const e = new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true, ...init });
    const got = vi.fn();
    document.addEventListener('keydown', got);
    act(() => { (document.activeElement ?? document.body).dispatchEvent(e); });
    document.removeEventListener('keydown', got);
    return got.mock.calls.length === 1 && !e.defaultPrevented;
  };
  const chip = <RunsInsideChip agent={{ runsInside: { name: 'Claude Code' } as never }} />;

  it.each([
    ['a terminal', <div className="xterm"><textarea /></div>],
    ['a terminal inside a dialog', <div role="dialog"><div className="xterm"><textarea /></div></div>],
    ['a text box', <input />],
    ['the message box', <textarea />],
  ])('Esc typed in %s reaches it while the mouse only rests on a chip, and the tooltip closes', (_name, field) => {
    act(() => root.render(<>{chip}{field}</>));
    act(() => host.querySelector<HTMLElement>('input, textarea')!.focus());
    over(host.querySelector('[data-tip]')!);
    expect(bubble()).not.toBeNull();
    expect(escape()).toBe(true);
    expect(bubble()).toBeNull();
  });

  it('Esc in a text field of a dialog closes only the tooltip, and one that cancels an input method\'s word is left alone', () => {
    act(() => root.render(<div role="dialog">{chip}<input /></div>));
    act(() => host.querySelector('input')!.focus());
    over(host.querySelector('[data-tip]')!);
    expect(escape({ isComposing: true })).toBe(true);
    expect(bubble()).not.toBeNull();
    expect(escape()).toBe(false);
    expect(bubble()).toBeNull();
    expect(escape()).toBe(true);
  });

  it('the first Esc closes a tooltip opened over a menu that was open before it, the next the menu', () => {
    const close = vi.fn();
    act(() => root.render(<>{chip}<MenuList label="Menu" root={[{ label: 'One', run: () => {} }]} anchor={() => new DOMRect(0, 0, 10, 10)} onClose={close} /></>));
    over(host.querySelector('[data-tip]')!);
    expect(bubble()).not.toBeNull();
    escape();
    expect(bubble()).toBeNull();
    expect(close).not.toHaveBeenCalled();
    escape();
    expect(close).toHaveBeenCalledTimes(1);
  });

  it('the first Esc closes a tooltip inside a popover, the next the popover', () => {
    const close = vi.fn();
    act(() => root.render(<Popover anchor={{ current: host }} label="Details" onClose={close}>{chip}</Popover>));
    act(() => document.querySelector<HTMLElement>('[data-tip]')!.focus());
    expect(bubble()).not.toBeNull();
    escape();
    expect(bubble()).toBeNull();
    expect(close).not.toHaveBeenCalled();
    escape();
    expect(close).toHaveBeenCalledWith(true);
  });

  it('the first Esc closes a tooltip inside the phone\'s agent sheet, the next the sheet', () => {
    const close = vi.fn();
    act(() => root.render(<AgentSheet agent={{ id: 'm/agent-1', name: 'One' } as never} onClose={close}>{chip}</AgentSheet>));
    act(() => document.querySelector<HTMLElement>('[data-tip]')!.focus());
    expect(bubble()).not.toBeNull();
    escape();
    expect(bubble()).toBeNull();
    expect(close).not.toHaveBeenCalled();
    escape();
    expect(close).toHaveBeenCalledTimes(1);
  });

  it('a control\'s tooltip and a chip\'s are one: opening either closes the other, and Esc closes it before the dialog', () => {
    const change = vi.fn();
    act(() => root.render(
      <Dialog.Root open onOpenChange={change}>
        <Dialog.Content aria-describedby={undefined}>
          <Dialog.Title>Start</Dialog.Title>
          <Tooltip text="What this is"><button type="button" id="info">i</button></Tooltip>
          {chip}
        </Dialog.Content>
      </Dialog.Root>,
    ));
    const info = document.querySelector<HTMLElement>('#info')!;
    const tip = () => document.querySelector<HTMLElement>('[role=tooltip]')!;
    const label = document.querySelector<HTMLElement>('[data-tip]')!;
    vi.useFakeTimers();
    try {
      act(() => { info.blur(); info.focus(); });
      expect(tip().hidden).toBe(false);
      over(label);
      expect(bubble()).not.toBeNull();
      expect(tip().hidden).toBe(true);
      act(() => { label.dispatchEvent(pointer('pointerout', 'mouse')); vi.advanceTimersByTime(400); });
      expect(bubble()).toBeNull();
      expect(tip().hidden).toBe(false); // the keyboard is still on it
      escape();
      expect(tip().hidden).toBe(true);
      expect(change).not.toHaveBeenCalled();
      escape();
      expect(change).toHaveBeenCalledWith(false);
      // Under a resting pointer it opens alone, and closes a moment after the pointer leaves.
      act(() => label.focus());
      act(() => { info.dispatchEvent(new MouseEvent('mouseover', { bubbles: true })); });
      expect(tip().hidden).toBe(false);
      expect(bubble()).toBeNull();
      act(() => { info.dispatchEvent(new MouseEvent('mouseout', { bubbles: true })); vi.advanceTimersByTime(400); });
      expect(tip().hidden).toBe(true);
      expect(bubble()).not.toBeNull();
    } finally {
      vi.useRealTimers();
    }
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
