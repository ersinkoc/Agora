import { Terminal } from '@xterm/xterm';
import { Unicode11Addon } from '@xterm/addon-unicode11';

export interface LastScreen {
  rows: string[];
  alternate: boolean;
  exitCode?: number;
}

// ADR-0100 C. Never mounted, with no keyboard, links, clipboard or channel for replies.
// Use the live renderer's cell widths even for a screen wider than the window.
export function lastScreen(cols: number, rows: number) {
  const term = new Terminal({ cols, rows, scrollback: 2000, disableStdin: true, allowProposedApi: true });
  term.loadAddon(new Unicode11Addon());
  term.unicode.activeVersion = '11';
  return {
    dispose: () => term.dispose(),
    resize: (width: number, height: number) => term.resize(width, height),
    write: (bytes: Uint8Array) => new Promise<void>(resolve => term.write(bytes, resolve)),
    finish(history: string[], code: number): LastScreen {
      const buffer = term.buffer.active;
      const screen: string[] = [];
      // A Stop can still print and scroll between the snapshot and exit.
      for (let i = 0; i < buffer.length; i++) {
        const line = buffer.getLine(i)?.translateToString(true) ?? '';
        (i < buffer.baseY ? history : screen).push(line);
      }
      while (screen.at(-1) === '') screen.pop();
      return { rows: screen, alternate: buffer.type === 'alternate', exitCode: code >= 0 ? code : undefined };
    },
  };
}
