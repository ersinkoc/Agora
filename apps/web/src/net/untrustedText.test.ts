import { describe, expect, it } from 'vitest';
import { visibleText } from './untrustedText';

// t-942: a task's detail keeps an emoji sequence whole and a CRLF line break as a break, and stays as strict as before for everything
// else an untrusted writer could hide in it.
describe('visibleText', () => {
  it('keeps emoji sequences whole and makes CRLF one line break', () => {
    const family = '\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}';
    const text = `Ship it ${family} ❤️ \u{1f44d}\u{1f3fd}‍♂️ 1️⃣\r\nnext line`;
    expect(visibleText(text)).toBe(`Ship it ${family} ❤️ \u{1f44d}\u{1f3fd}‍♂️ 1️⃣\nnext line`);
  });

  it('still shows a lone or misplaced joiner or selector as its escape', () => {
    expect(visibleText('a‍b')).toBe('a\\u{200d}b');
    expect(visibleText('‍')).toBe('\\u{200d}');
    expect(visibleText('\u{1f468}‍x')).toBe('\u{1f468}\\u{200d}x');
    expect(visibleText('x️')).toBe('x\\u{fe0f}');
    expect(visibleText('\u{1f468}‍‍\u{1f469}')).toBe('\u{1f468}\\u{200d}\\u{200d}\u{1f469}');
  });

  it('still escapes direction controls and every other hidden character', () => {
    expect(visibleText('safe‮txt.exe')).toBe('safe\\u{202e}txt.exe');
    expect(visibleText('⁦x⁩ ‎‏؜')).toBe('\\u{2066}x\\u{2069} \\u{200e}\\u{200f}\\u{61c}');
    expect(visibleText('a​b﻿c\u{e0041}')).toBe('a\\u{200b}b\\u{feff}c\\u{e0041}');
    // A direction control inside a sequence breaks it: the joiner beside it is escaped too.
    expect(visibleText('\u{1f468}‮‍\u{1f469}')).toBe('\u{1f468}\\u{202e}\\u{200d}\u{1f469}');
  });

  it('still escapes C0 and C1 controls and a lone CR', () => {
    expect(visibleText('\x1b[2J\x07end')).toBe('\\u{1b}[2J\\u{7}end');
    expect(visibleText('\u009b31m')).toBe('\\u{9b}31m');
    expect(visibleText('over\rwrite')).toBe('over\\u{d}write');
    expect(visibleText('\u{1f468}\x1b‍\u{1f469}')).toBe('\u{1f468}\\u{1b}\\u{200d}\u{1f469}');
    expect(visibleText('tab\tand\nbreak')).toBe('tab\tand\nbreak');
  });
});
