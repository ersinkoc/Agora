import { describe, expect, it } from 'vitest';
import { isTerminalReply } from './replies';

describe("the terminal's own replies", () => {
  it('are told apart from keys and pastes', () => {
    for (const reply of ['\x1b[I', '\x1b[O', '\x1b[?1;2c', '\x1b[>0;276;0c', '\x1b[0n', '\x1b[?997;1n', '\x1b[?997;2n', '\x1b[24;80R', '\x1b[?2004;1$y',
      '\x1b[8;37;120t', '\x1b]11;rgb:1e1e/1e1e/1e1e\x1b\\', '\x1b]10;rgb:ffff/ffff/ffff\x07', '\x1bP1$r0m\x1b\\', '\x1bP>|xterm.js(5.5.0)\x1b\\',
      '\x1bP!|00000000\x1b\\', '\x1b[?0u', '\x1b[?15u', '\x1b[?1;5R', '\x1b[?3;7;1R', '\x1b[<35;10;5M', '\x1b[<43;1;1M']) {
      expect(isTerminalReply(reply), JSON.stringify(reply)).toBe(true);
    }
    // Keys, pastes and mouse reports the person makes are input: they still raise the question without a grant.
    for (const key of ['a', 'ls\r', '\x1b[A', '\x1bOR', '\x1b[1;5R', '\x1b[1;2R', '\x1b[1;16R', '\x1b[15~', '\x1b[200~text\x1b[201~',
      '\x1b[<0;10;5M', '\x1b[<0;10;5m', '\x1b[<32;10;5M', '\x1b[<64;10;5M', '\x1b[13;5u', '\x1b[27;5;13~', '\x1b[Itext', 'I', '\x03']) {
      expect(isTerminalReply(key), JSON.stringify(key)).toBe(false);
    }
  });
});
