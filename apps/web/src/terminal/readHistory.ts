// ADR-0186. Only ADR-0100 kind 4 replay frames contain retained rows. The node
// emits wrapped runs without a separator, CRLF between logical lines, SGR for
// styles, and a final cursor move with padding feeds (agora-node/src/history.rs).
import type { LastScreen, lastScreen } from './lastScreen';
import { HISTORY_PENDING_MAX, snapshotAfterSize } from './frames';
import type { TerminalSource } from './source';

export function historyRows(history?: Uint8Array): string[] {
  if (!history?.length || history.length > HISTORY_PENDING_MAX) return [];
  const text = new TextDecoder().decode(history)
    .replace(/\x1b\[\d+;1H\n*$/, '')
    .replace(/\x1b(?:\[[0-9;?]*[a-zA-Z]|\(B)|\x0f/g, '')
    .replace(/\r\n$/, '');
  return text.trim() ? text.split('\r\n') : [];
}

// One snapshot per explicit request. Never type, resize, or retain the live screen.
/** `waitMs`: how long the machine gets to answer; t-13780: shorter for an ended agent whose terminal it no longer lists. */
/** `done('gone')`: the machine no longer has this terminal (`agent.not_found`), said at once, not after the wait. */
export function readHistory(source: TerminalSource, historyLines: number, done: (rows?: string[] | 'gone' | 'denied', screen?: LastScreen) => void, waitMs = 10000, ended = false) {
  let closed = false;
  let reader: ReturnType<typeof lastScreen> | undefined;
  let history: string[] = [];
  let cols = 80, rows = 24;
  let queue = Promise.resolve();
  // Only for an ended terminal. Pair a snapshot with its size, then parse in
  // order, including any final bytes before exit. A new snapshot replaces it.
  const replay = ended ? snapshotAfterSize(event => {
    queue = queue.then(async () => {
      if (closed) return;
      switch (event.type) {
        case 'resize':
          cols = event.cols;
          rows = event.rows;
          reader?.resize(cols, rows);
          break;
        case 'snapshot': {
          const parser = await import('./lastScreen');
          if (closed) return;
          history = historyRows(event.history);
          reader?.dispose();
          reader = parser.lastScreen(cols, rows);
          await reader.write(event.bytes);
          break;
        }
        case 'data':
          await reader?.write(event.bytes);
          event.done?.();
          break;
        case 'exit': {
          const screen = reader?.finish(history, event.code);
          close();
          done(history, screen);
        }
      }
    }).catch(() => { if (!closed) { close(); done(); } });
  }) : undefined;
  const close = () => {
    if (closed) return;
    closed = true;
    clearTimeout(timer);
    replay?.dispose();
    reader?.dispose();
    session?.close();
  };
  const expire = () => { close(); done(); };
  let timer = setTimeout(expire, waitMs);
  let answered = false;
  let session: ReturnType<TerminalSource['connect']> | undefined;
  try {
    session = source.connect(event => {
      if (!closed && replay && !(event.type === 'snapshot' && !event.bytes.length)) {
        // The short wait is for the machine. Give the phone its own bounded
        // time for loading xterm, parsing the screen and getting the exit.
        if (!answered && event.type === 'snapshot') {
          answered = true;
          clearTimeout(timer);
          timer = setTimeout(expire, 10000);
        }
        replay.push(event);
        return;
      }
      if (event.type === 'data') event.done?.();
      if (closed || (event.type !== 'snapshot' && event.type !== 'exit')) return;
      close();
      done(event.type === 'snapshot' ? historyRows(event.history) : []);
    }, {
      historyLines,
      // t-13780: an ended agent's terminal is refused at once; a loss of access also clears an open screen.
      onRefused: (code) => {
        if (closed) return;
        if (ended && code === 'auth.forbidden') {
          close();
          done('denied');
        } else if (code === 'agent.not_found') {
          close();
          done('gone');
        }
      },
    });
    if (closed) session.close(); // A local source can answer synchronously.
  } catch {
    if (!closed) { close(); done(); }
  }
  return close;
}
