// @vitest-environment jsdom
// #1073: on a touch screen every control inside a chat entry takes a finger (a 44 px hit area, --tap), and the small ones keep their
// drawn size. jsdom cannot lay out or hit-test, so this checks the wiring: each control carries a class whose touch rule gives it --tap,
// and those rules are in the coarse-pointer block only (a mouse keeps the dense size). `scripts/e2e-chat-touch.mjs` measures the real
// hit areas in Chromium at 390 × 844.
import { readFileSync } from 'node:fs';
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { renderToStaticMarkup } from 'react-dom/server';
import { beforeAll, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import { demoConversation, demoRichConversation } from '../demoChat';
import type { ChatLine } from '../net/chat';
import { transcript } from '../net/transcript';
import { FilesChanged, Item } from './ChatEntry';
import { readStyles, touchRules } from '../design/readStyles';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
const css = readStyles();
const { coarse, rest: outside } = touchRules(css);

// What gives a control --tap on a touch screen, and how: a rule of the coarse block, or a `pointer-coarse:` utility of at least 44 px.
const TOUCH = [
  'tap-target', // an invisible box around it, --tap each way it falls short (chips, underlined text buttons)
  'tap-inline', // padding above and below each piece of a link in a sentence
  'ide-iconbtn', // --tap both ways (the Copy buttons)
  'button', // --tap tall
  'pointer-coarse:min-h-11', // rows and full-width buttons: 2.75rem = 44 px
  'pointer-coarse:py-3.5', // a line of small text (1rem) with 0.875rem above and below: 44 px
];

beforeAll(() => {
  // The Copy buttons are drawn only where the browser can copy.
  Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText: async () => {} } });
});
beforeEach(() => setLanguage('en'));

const L = (id: number, over: Partial<ChatLine>): ChatLine => ({ id, atMs: 0, role: 'agent', kind: 'text', text: '', path: '', ...over });
// Beyond the gallery's two conversations: a call that printed more than its tail, a change of more than 200 lines, and two plans (the
// first is folded as an earlier plan).
const extra: ChatLine[] = [
  L(901, { kind: 'plan', text: 'one\ntwo' }),
  L(902, { kind: 'tool', text: '{"tool":"execute","arguments":{"command":"make"}}', callId: 'c902', callKind: 'run', status: 'completed', output: Array.from({ length: 40 }, (_, i) => `line ${i}`).join('\n') }),
  L(903, { kind: 'diff', path: 'big.rs', text: `--- a/big.rs\n+++ b/big.rs\n@@ -1,1 +1,300 @@\n${Array.from({ length: 300 }, (_, i) => `+l${i}`).join('\n')}` }),
  L(904, { kind: 'plan', text: 'one\ntwo\nthree' }),
];

function drawn(lines: ChatLine[]): HTMLElement {
  const host = document.createElement('div');
  host.innerHTML = renderToStaticMarkup(<>
    {transcript(lines).map((i) => <Item key={i.id} item={i} notice={() => null} onShowRequest={() => {}} />)}
    <FilesChanged lines={lines} onGo={() => {}} onReview={() => {}} />
  </>);
  return host;
}
const controls = (host: HTMLElement) => [...host.querySelectorAll<HTMLElement>('a[href], button, summary')];
const name = (el: HTMLElement) => `${el.tagName.toLowerCase()} "${(el.getAttribute('aria-label') || el.textContent || '').trim().slice(0, 40)}"`;

describe('#1073: a 44 px hit area for every control in a chat entry on a touch screen', () => {
  it('the coarse-pointer block has the invisible target and the inline padding, both sized from --tap, and nothing outside it does', () => {
    expect(coarse).toMatch(/\.tap-target \{ position: relative; \}/);
    expect(coarse).toMatch(/\.tap-target::before \{ content: ''; position: absolute; inset-block: min\(0px, calc\(\(100% - var\(--tap\)\) \/ 2\)\); inset-inline: min\(0px, calc\(\(100% - var\(--tap\)\) \/ 2\)\); \}/);
    expect(coarse).toMatch(/\.tap-inline \{ position: relative; padding-block: calc\(var\(--tap\) \/ 2 - 0\.5em\); \}/);
    // A link's words stay above a neighbouring link's reach.
    expect(coarse).toMatch(/\.tap-inline > span \{ position: relative; z-index: 1; \}/);
    expect(outside).not.toMatch(/\.tap-(target|inline)/);
    // The rules the other classes rely on.
    expect(coarse).toMatch(/\.button,[^{]*\{ min-height: var\(--tap\); \}/);
    expect(coarse).toMatch(/\.ide-iconbtn, \.menu-tile \{ min-width: var\(--tap\); \}/);
  });

  for (const [label, lines] of [['the plain conversation', demoConversation()], ['the rich conversation', demoRichConversation()], ['long output, a long change, an earlier plan', extra]] as const) {
    it(`every link, button and fold in ${label} carries a touch rule`, () => {
      const list = controls(drawn([...lines]));
      expect(list.length).toBeGreaterThan(3);
      for (const el of list) expect(TOUCH.some((c) => el.classList.contains(c)), name(el)).toBe(true);
    });
  }

  it('the file chips and the "redirect notes" link keep their drawn size and grow an invisible target instead', () => {
    const host = drawn(demoConversation());
    const chips = [...host.querySelectorAll<HTMLElement>('[data-files-changed] li button')];
    expect(chips.length).toBeGreaterThanOrEqual(2);
    for (const chip of chips) {
      expect(chip.classList.contains('tap-target'), name(chip)).toBe(true);
      expect(chip.classList.contains('h-6'), name(chip)).toBe(true);
      expect([...chip.classList].some((c) => c.startsWith('pointer-coarse:')), name(chip)).toBe(false);
    }
    // Their rows sit far enough apart that two targets never overlap: 1.5rem names, 1.25rem between rows on touch, Review among them.
    expect(host.querySelector('[data-files-changed] ul')?.classList.contains('pointer-coarse:gap-y-5')).toBe(true);
    expect(host.querySelector('[data-files-changed]')?.classList.contains('pointer-coarse:gap-y-5')).toBe(true);
    const link = [...host.querySelectorAll<HTMLElement>('a[href]')].find((a) => a.textContent === 'redirect notes');
    expect(link?.classList.contains('tap-inline')).toBe(true);
    // Its words are in the span the rule raises, and the entry keeps that order to itself.
    expect(link?.firstElementChild?.tagName).toBe('SPAN');
    expect(link?.closest('[data-role=agent]')?.classList.contains('isolate')).toBe(true);
  });

  it('a message\'s foot holds Copy, then its time: on hover with a mouse, on a press with a finger, always there for a screen reader', () => {
    const coarseWas = window.matchMedia;
    let coarseNow = true;
    window.matchMedia = ((q: string) => ({ matches: q === '(pointer: coarse)' && coarseNow, media: q, addEventListener() {}, removeEventListener() {} })) as never;
    const host = document.createElement('div'); document.body.append(host);
    const root = createRoot(host);
    act(() => root.render(<>{transcript(demoConversation()).map((i) => <Item key={i.id} item={i} notice={() => null} />)}</>));
    for (const [message, foot, words] of [['[data-role=agent]', '[data-reply-foot]', 'Copy reply'], ['[data-role=user]', '[data-user-foot] > div', 'Copy message']] as const) {
      const el = host.querySelector<HTMLElement>(message) as HTMLElement;
      const row = (el.querySelector(foot) ?? el.parentElement?.querySelector(foot)) as HTMLElement;
      expect(row.firstElementChild?.getAttribute('aria-label')).toBe(words);
      expect(row.lastElementChild?.textContent).toMatch(/\d{1,2}:\d{2}/);
      // Not drawn on touch until the message is pressed, but never out of a screen reader's reach; another press puts it away.
      expect(row.classList.contains('pointer-coarse:sr-only')).toBe(true);
      act(() => el.click());
      expect(row.classList.contains('pointer-coarse:sr-only')).toBe(false);
      expect(row.classList.contains('pointer-coarse:h-11')).toBe(true);
      act(() => (row.firstElementChild as HTMLElement).click()); // Copy itself is not such a press
      expect(row.classList.contains('pointer-coarse:sr-only')).toBe(false);
      act(() => el.click());
      expect(row.classList.contains('pointer-coarse:sr-only')).toBe(true);
      // With a mouse a press on the words does nothing: the row comes with the pointer.
      coarseNow = false;
      act(() => el.click());
      expect(row.classList.contains('pointer-coarse:sr-only')).toBe(true);
      expect(row.classList.contains('group-hover/msg:opacity-100')).toBe(true);
      expect(row.classList.contains('focus-within:opacity-100')).toBe(true);
      coarseNow = true;
    }
    act(() => root.unmount()); host.remove(); window.matchMedia = coarseWas;
  });
});
