import { Terminal } from '@xterm/xterm';
import { expect, it } from 'vitest';
import { reconnectLine } from './reconnectLine';

const encode = (s: string) => new TextEncoder().encode(s);
const repaint = encode('\x1b[?1049l\x1b[?6l\x1b[4l\x1b[0m\x1b(B\x0f\x1b[?7h\x1b[r\x1b[2J\x1b[Hlive');

it.each([12, 80])('adds exactly one row before the repaint at %i columns, even with stale modes', async (cols) => {
  const term = new Terminal({ allowProposedApi: true, rows: 4, cols, scrollback: 100 });
  const write = (value: string | Uint8Array) => new Promise<void>(done => term.write(value, done));
  try {
    await write('kept\r\nA\r\nB\r\nC\r\nD\x1b[2;3r\x1b[?6h\x1b[4h\x1b[7m');
    const gap = reconnectLine(repaint, 'Reconnected · Output while offline may be missing');
    expect(gap).toBeDefined();
    await write(new Uint8Array([...(gap ?? []), ...repaint]));
    const buffer = term.buffer.active;
    expect(buffer.baseY).toBe(2);
    expect(buffer.getLine(0)?.translateToString(true)).toBe('kept');
    expect(buffer.getLine(1)?.translateToString(true)).toMatch(/^Reconnected/);
    expect(buffer.getLine(2)?.translateToString(true)).toBe('live');
    expect([buffer.cursorX, buffer.cursorY]).toEqual([4, 0]);
  } finally {
    term.dispose();
  }
});

it('leaves alternate screens and unfamiliar repaint formats untouched', () => {
  expect(reconnectLine(encode('\x1b[?1049h'), 'gap')).toBeUndefined();
  expect(reconnectLine(encode('older snapshot'), 'gap')).toBeUndefined();
});
