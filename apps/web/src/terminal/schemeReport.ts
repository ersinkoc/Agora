// A program can ask whether the terminal is dark or light (`CSI ? 996 n`) and be told when that changes (DEC private mode 2031): the
// answer is `CSI ? 997 ; 1 n` for dark and `CSI ? 997 ; 2 n` for light. xterm.js knows neither. The answers are the terminal's own, never
// a key of the person's (replies.ts), and nothing is said to a program that did not ask.
import type { KeyParser } from './keys';

export type Drawn = 'dark' | 'light';

/** Which of the two a background (`#rrggbb`) is: the same middle a program takes when it reads the answer to OSC 11 itself.
 *  Dark, the default, for what is not such a colour. */
export function drawnOf(background: string): Drawn {
  const [r, g, b] = [1, 3, 5].map((i) => Number.parseInt(background.slice(i, i + 2), 16)) as [number, number, number];
  return 0.299 * r + 0.587 * g + 0.114 * b >= 127.5 ? 'light' : 'dark';
}

const ASK = 996;
const MODE = 2031;
const line = (drawn: Drawn) => `\x1b[?997;${drawn === 'dark' ? 1 : 2}n`;

export class SchemeReport {
  private told: Drawn | undefined;
  /** `drawn`: which of the two the terminal shows now. */
  constructor(private readonly drawn: () => Drawn, private readonly reply: (data: string) => void) {}

  /** The terminal's colours were set again: a program that asked hears of a change between dark and light, never of a change within one. */
  repainted(): void {
    const now = this.told && this.drawn();
    if (!now || now === this.told) return;
    this.told = now;
    this.reply(line(now));
  }

  register(p: KeyParser): void {
    const has = (a: (number | number[])[], n: number) => a.some((x) => x === n);
    // Each returns false for what it does not own, so xterm.js still sees the other modes of the same sequence.
    p.registerCsiHandler({ prefix: '?', final: 'h' }, (a) => { if (has(a, MODE)) this.told = this.drawn(); return false; });
    p.registerCsiHandler({ prefix: '?', final: 'l' }, (a) => { if (has(a, MODE)) this.told = undefined; return false; });
    p.registerCsiHandler({ prefix: '?', final: 'n' }, (a) => {
      if (a.length !== 1 || a[0] !== ASK) return false;
      this.reply(line(this.drawn()));
      return true;
    });
    // "Do you know this mode?" (DECRQM): a program such as Neovim switches it on only after a yes. 1 is on, 2 is off.
    p.registerCsiHandler({ prefix: '?', intermediates: '$', final: 'p' }, (a) => {
      if (a.length !== 1 || a[0] !== MODE) return false;
      this.reply(`\x1b[?${MODE};${this.told ? 1 : 2}$y`);
      return true;
    });
    p.registerEscHandler({ final: 'c' }, () => { this.told = undefined; return false; });
  }
}
