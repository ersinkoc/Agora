// @vitest-environment jsdom
// t-18637 (T44, by place): a pointer's press on an answer that was moved a moment ago sends nothing and says so; keys, a person's own
// scroll and a button that stands still never wait. The browser's part (an observer that tells late) is held by the e2e scripts.
import { readdirSync, readFileSync, statSync } from 'node:fs';
import { join } from 'node:path';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import { AnswerButton } from './AnswerButton';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let root: Root;
let host: HTMLDivElement;
let top = 100;
let sent = 0;
const button = () => host.querySelector('button')!;
const said = () => { const el = document.querySelector<HTMLElement>('[data-answer-moved]'); return el && !el.hidden ? el.textContent : ''; };
const scrolls = (el: HTMLElement) => { el.style.overflow = 'auto'; Object.defineProperty(el, 'scrollHeight', { value: 500 }); };
const press = (detail = 1) => act(() => { button().dispatchEvent(new MouseEvent('click', { bubbles: true, detail })); });
beforeEach(() => {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'performance', 'Date'] });
  setLanguage('en');
  top = 100; sent = 0;
  host = document.createElement('div');
  document.body.append(host);
  vi.spyOn(HTMLButtonElement.prototype, 'getBoundingClientRect').mockImplementation(() => new DOMRect(20, top - host.scrollTop, 80, 32));
  root = createRoot(host);
  act(() => root.render(<AnswerButton onClick={() => { sent++; }}>Allow</AnswerButton>));
  act(() => { vi.advanceTimersByTime(5000); });
});
afterEach(() => { act(() => { root.unmount(); vi.advanceTimersByTime(5000); }); host.remove(); vi.restoreAllMocks(); vi.useRealTimers(); });

describe('an answer is taken where the person aimed it', () => {
  it('goes at once from a button that stands still, also after a long time', () => {
    press();
    act(() => { vi.advanceTimersByTime(60_000); });
    press();
    expect(sent).toBe(2);
    expect(said()).toBe('');
  });

  it('sends nothing from a button that was just moved, says so, and answers again after the dwell', () => {
    top += 60;
    press();
    expect(sent).toBe(0);
    expect(said()).toBe('Look again, then press.');
    act(() => { vi.advanceTimersByTime(599); });
    press();
    expect(sent).toBe(0);
    act(() => { vi.advanceTimersByTime(2); });
    press();
    expect(sent).toBe(1);
  });

  it('remembers a move for the whole press, however long it is held', () => {
    top += 60;
    act(() => { button().dispatchEvent(new PointerEvent('pointerdown', { bubbles: true })); vi.advanceTimersByTime(700); button().dispatchEvent(new PointerEvent('pointerup', { bubbles: true })); });
    press();
    expect(sent).toBe(0);
    expect(said()).toBe('Look again, then press.');
    press();
    expect(sent).toBe(1);
  });

  it('takes a key and a click without a pointer at once: they are aimed by focus', () => {
    top += 60;
    press(0);
    expect(sent).toBe(1);
  });

  it('takes a move of a few pixels for none, but not many of them in a row', () => {
    top += 6;
    press();
    expect(sent).toBe(1);
    top += 6;
    press();
    expect(sent).toBe(1);
  });

  it('does not wait after the person scrolled, and waits after a scroll nobody made', () => {
    scrolls(host);
    act(() => { host.dispatchEvent(new WheelEvent('wheel', { bubbles: true, deltaY: 60 })); });
    host.scrollTop = 60;
    press();
    expect(sent).toBe(1);
    act(() => { vi.advanceTimersByTime(5000); });
    host.scrollTop = 0;
    press();
    expect(sent).toBe(1);
  });

  it('excuses only the box the person scrolled, not one round it that moved by itself', () => {
    const inner = document.createElement('div');
    host.append(inner);
    const spot = inner.appendChild(document.createElement('div'));
    const inside = createRoot(spot);
    act(() => inside.render(<AnswerButton onClick={() => { sent++; }}>Deny</AnswerButton>));
    scrolls(host); scrolls(inner);
    const deny = spot.querySelector('button')!;
    vi.spyOn(deny, 'getBoundingClientRect').mockImplementation(() => new DOMRect(20, 300 - host.scrollTop - inner.scrollTop, 80, 32));
    const go = () => act(() => { deny.dispatchEvent(new MouseEvent('click', { bubbles: true, detail: 1 })); });
    act(() => { vi.advanceTimersByTime(5000); });
    go(); // takes the mocked place
    act(() => { vi.advanceTimersByTime(5000); });
    sent = 0;
    act(() => { inner.dispatchEvent(new WheelEvent('wheel', { bubbles: true, deltaY: 60 })); });
    inner.scrollTop = 60;
    go();
    expect(sent).toBe(1);
    act(() => { inner.dispatchEvent(new WheelEvent('wheel', { bubbles: true, deltaY: 60 })); });
    inner.scrollTop = 90;
    host.scrollTop = 40;
    go();
    expect(sent).toBe(1);
    act(() => inside.unmount());
  });

  it('waits from its first picture, so the second click of a double click on what opened its dialog sends nothing', () => {
    const show = (el: React.ReactElement) => act(() => root.render(el));
    show(<AnswerButton key="came" onClick={() => { sent++; }}>Allow</AnswerButton>);
    press();
    expect(sent).toBe(0);
    expect(said()).toBe('Look again, then press.');
    act(() => { vi.advanceTimersByTime(601); });
    press();
    expect(sent).toBe(1);
  });

  it('counts neither typing nor a scroll of another box as the person\'s scroll of this one', () => {
    scrolls(host);
    const field = document.createElement('textarea');
    const other = document.createElement('div');
    host.append(field);
    document.body.append(other);
    for (const event of [() => field.dispatchEvent(new KeyboardEvent('keydown', { key: ' ', bubbles: true })), () => field.dispatchEvent(new KeyboardEvent('keydown', { key: 'a', bubbles: true })), () => other.dispatchEvent(new WheelEvent('wheel', { bubbles: true, deltaY: 60 }))]) {
      act(() => { vi.advanceTimersByTime(5000); event(); });
      host.scrollTop += 60;
      press();
      expect(sent).toBe(0);
    }
    other.remove();
  });

  it('says it when the button moved away or went while it was held, and not when the person let go beside it', () => {
    const hold = (after: () => void) => act(() => {
      button().dispatchEvent(new PointerEvent('pointerdown', { bubbles: true }));
      after();
      document.body.dispatchEvent(new PointerEvent('pointerup', { bubbles: true, clientX: 40, clientY: 110 }));
    });
    hold(() => {});
    expect(said()).toBe('');
    hold(() => { top += 60; });
    expect(said()).toBe('Look again, then press.');
    expect(sent).toBe(0);
  });

  it('keeps what the caller says of the button', () => {
    act(() => root.render(<AnswerButton aria-disabled disabled={false} variant="primary" size="sm">Allow</AnswerButton>));
    expect(button().getAttribute('aria-disabled')).toBe('true');
    expect(button().className).toContain('kit-btn--primary');
    expect(button().type).toBe('button');
  });
});

// One place for the rule, so a new card cannot forget it: a button that says one of these words is an `AnswerButton`.
const ANSWERS = ['approval-deny', 'approval-allow', 'board-review-accept', 'board-review-return', 'start-confirm-skip-yes', 'pair-deny', 'pair-approve', 'pair-confirm-yes', 'give-refused-allow',
  'grant-allow', 'typing-bar-allow', 'typing-restore-allow', 'start-grant-confirm', 'coordinator-grant-confirm', 'pair-window-allow', 'device-request-approve'];
const files = (dir: string): string[] => readdirSync(dir).flatMap((name) => {
  const path = join(dir, name);
  return statSync(path).isDirectory() ? files(path) : /\.tsx$/.test(name) && !/\.test\.tsx$|allery/.test(name) ? [path] : [];
});
it('every button that answers is the one that knows its place', () => {
  const src = join(process.cwd(), 'src');
  const wrong: string[] = [];
  let seen = 0;
  for (const file of files(src)) {
    const text = readFileSync(file, 'utf8');
    for (const word of [...ANSWERS.map((w) => `t('${w}')`), 'allowAlwaysWord()}']) {
      for (let i = text.indexOf(word); i >= 0; i = text.indexOf(word, i + 1)) {
        const opened = [...text.slice(0, i).matchAll(/<(\/?)([A-Za-z.]*[Bb]utton)\b/g)].pop();
        if (!opened || opened[1]) continue; // the word in a line of text, not in a button
        seen++;
        if (opened[2] !== 'AnswerButton') wrong.push(`${file.slice(src.length + 1)}: ${word} in <${opened[2]}>`);
      }
    }
  }
  expect(wrong).toEqual([]);
  expect(seen).toBeGreaterThanOrEqual(25);
});
