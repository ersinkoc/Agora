import { Terminal } from '@xterm/xterm';
import { expect, it } from 'vitest';
import { historyCapLine, reconnectLine } from './reconnectLine';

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

// ADR-0100 Amendment B: a reconnect's replay replaces what the pane had (the node's replay erases its scrollback first), so a long
// pane history does not grow it, and the cap line stands above the replay when it was cut.
it('replaces the pane\'s longer history with the replay, and keeps the cap line above it', async () => {
  const term = new Terminal({ allowProposedApi: true, rows: 4, cols: 40, scrollback: 1000 });
  const write = (value: string | Uint8Array) => new Promise<void>(done => term.write(value, done));
  try {
    await write(Array.from({ length: 100 }, (_, i) => `old ${i}`).join('\r\n'));
    expect(term.buffer.active.length - 4).toBeGreaterThan(20);
    // The node's replay: its own erases, two lines replayed off the screen into scrollback, then the screen.
    const history = encode('\x1b[?1049l\x1b[r\x1b[?6l\x1b[4l\x1b[?7h\x1b[0m\x1b(B\x0f\x1b[2J\x1b[3J\x1b[Hone\r\ntwo\r\n\x1b[4;1H\n\n\n');
    const screen = encode('\x1b[2J\x1b[Hscreen');
    const cap = historyCapLine('Output before this may be missing');
    await write(new Uint8Array([...history, ...screen, ...cap]));
    const buffer = term.buffer.active;
    const lines = Array.from({ length: buffer.length }, (_, i) => buffer.getLine(i)?.translateToString(true));
    expect(lines.some((l) => l?.startsWith('old 0'))).toBe(false);
    expect(lines.filter((l) => l === 'one' || l === 'two')).toHaveLength(2);
    expect(lines.some((l) => l === 'Output before this may be missing')).toBe(true);
  } finally {
    term.dispose();
  }
});
