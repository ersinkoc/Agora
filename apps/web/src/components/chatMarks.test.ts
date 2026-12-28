// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { chatMarks, markRanges, marksSupported } from './chatMarks';

const dom = (html: string) => { const el = document.createElement('div'); el.innerHTML = html; return el; };
const words = (html: string, term: string) => markRanges(dom(html), term).map((r) => r.toString());

describe('markRanges (t-16198)', () => {
  it('finds a match in formatted text, also over a change of style, and leaves the elements as they are', () => {
    const el = dom('<p>The <strong>bas</strong>ket and the <code>basket</code>.</p>');
    const before = el.innerHTML;
    const ranges = markRanges(el, 'basket');
    expect(ranges.map((r) => r.toString())).toEqual(['basket', 'basket']);
    expect(ranges[0]?.startContainer.parentElement?.tagName).toBe('STRONG');
    expect(ranges[1]?.startContainer).toBe(ranges[1]?.endContainer);
    expect(el.innerHTML).toBe(before);
  });

  it('never joins two blocks into one match', () => {
    expect(words('<ul><li>bas</li><li>ket</li></ul>', 'basket')).toEqual([]);
    expect(words('<table><tbody><tr><td>12</td><td>34</td></tr></tbody></table>', '23')).toEqual([]);
    expect(words('<div>one<p>two</p>three</div>', 'onetwo')).toEqual([]);
  });

  it('leaves out a button, words for a screen reader and the foot', () => {
    expect(words('<div><span class="sr-only">You: </span>are you there<button>you</button><div data-user-foot>you 9:05</div></div>', 'you')).toEqual(['you']);
  });

  it('ends a match in the node it ends in', () => {
    const [r] = markRanges(dom('<p>one <b>two</b> three</p>'), 'two');
    expect([r?.startContainer.textContent, r?.startOffset, r?.endContainer.textContent, r?.endOffset]).toEqual(['two', 0, 'two', 3]);
    expect(markRanges(dom('<p></p>'), 'x')).toEqual([]);
    expect(markRanges(dom('<p>a a a</p>'), 'a', 2)).toHaveLength(2);
  });
});

describe('chatMarks (t-16198)', () => {
  const highlights = new Map<string, Set<AbstractRange>>();
  beforeEach(() => { highlights.clear(); vi.stubGlobal('CSS', { highlights }); vi.stubGlobal('Highlight', class extends Set {}); });
  afterEach(() => vi.unstubAllGlobals());

  it('holds the marks of two conversations and takes away only its own', () => {
    const [a, b] = [chatMarks(), chatMarks()];
    const some = markRanges(dom('<p>x x x</p>'), 'x');
    a.set(some.slice(0, 2), some.slice(0, 1));
    b.set(some.slice(2));
    expect(highlights.get('chat-find')?.size).toBe(3);
    expect(highlights.get('chat-find-now')?.size).toBe(1);
    a.set(some.slice(1, 2));
    expect(highlights.get('chat-find')?.size).toBe(2);
    expect(highlights.has('chat-find-now')).toBe(false);
    a.clear(); b.clear();
    expect(highlights.size).toBe(0);
  });

  it('does nothing in a browser without highlights', () => {
    vi.stubGlobal('CSS', {});
    expect(marksSupported()).toBe(false);
    const marks = chatMarks();
    marks.set(markRanges(dom('<p>x</p>'), 'x'));
    marks.clear();
  });
});
