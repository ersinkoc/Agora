// ADR-0100 repaints start by selecting the program's screen. Only a normal-screen repaint
// replaces the rows we use below. An alternate screen has no scrollback of its own.
const normal = new TextEncoder().encode('\x1b[?1049l');

export function reconnectLine(snapshot: Uint8Array, label: string): Uint8Array | undefined {
  if (!normal.every((byte, i) => snapshot[i] === byte)) return undefined;
  // Use only the local translation. Drop control characters before writing to the emulator.
  const text = label.replace(/[\x00-\x1f\x7f-\x9f]/g, ' ');
  // Leave the alternate screen, cancel stale margins and pen, then write on the first row
  // with wrapping off. A line feed at the bottom moves exactly that row into scrollback.
  // The following snapshot restores the screen and modes in the same synchronized write.
  return new TextEncoder().encode(
    '\x1b[?1049l\x1b[?6l\x1b[r\x1b[4l\x1b(B\x0f\x1b[0m\x1b[2K\x1b[?7l' +
    '\x1b[1m' + text + '\x1b[0m\x1b[?7h\x1b[9999;1H\n',
  );
}

/** ADR-0100 Amendment B: the line written above a replay that was cut (the node no longer had it all), so the person knows the lines
 *  before it may be missing. Written after the screen, on a row of its own, and scrolled into the scrollback (one line feed), it stays
 *  just above the live prompt: a screen clear that follows would erase it, as the node's own replay starts with one. */
export function historyCapLine(label: string): Uint8Array {
  const text = label.replace(/[\x00-\x1f\x7f-\x9f]/g, ' ');
  // As reconnectLine: cancel origin mode and the scroll margins first (an absolute row would otherwise be read inside them); a row of
  // its own (the screen's cursor may sit on a row with text), that row cleared, the words without wrapping, then scrolled up.
  return new TextEncoder().encode(`\x1b(B\x0f\x1b[0m\x1b[?6l\x1b[r\x1b[?7l\r\n\x1b[9999;1H\x1b[2K` + text + '\x1b[?7h\n');
}
