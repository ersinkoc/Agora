import { useCallback, useEffect, useRef, useState } from 'react';
import type { DiffSource } from './diff';
import type { FileItem } from './files';

// When a view of an agent's folder (Changes, Files, File manager) reads it again by itself (t-14323). The machine says every few seconds
// that the folder moved for as long as an agent writes, and each read is the diff, the open file and the folders in sight, over a phone's
// connection too. So the signs only ask for a read, and the read waits:
//  - while the page is hidden: one read when it is in view again (a pane behind another tab is not on the page at all, and reads when it is);
//  - while the view's last read is still on its way. Every request ends (the connection's end or the hub's deadline ends it), but an answer that
//    cannot be read leaves it open until the connection ends, so a read is waited for no longer than READ_LOST_MS;
//  - until READ_MS after the last one, and longer after a large one, so one view takes READ_BYTES a second at most. Not when the agent's
//    state moved: at the end of a turn a person looks. (What the person asks for with Refresh never waits; the views read it themselves.)

export const READ_MS = 5_000;
export const READ_BYTES = 8 * 1024;
export const READ_LOST_MS = 120_000;

export function useReadAgain(changed: number | undefined, mark: string | undefined, since: number | undefined): {
  /** Grows by one when it is time to read again. */
  turn: number;
  /** Tells of a read (also a first one, or one the person asked for): what it brings, whose size `bytes` says. */
  reading: <T>(read: Promise<T>, bytes: (got: T) => number) => Promise<T>;
} {
  const [turn, setTurn] = useState(0);
  const [clock] = useState(() => ({ last: Date.now(), bytes: 0, open: new Set<{ at: number }>(), asked: false, now: false, timer: undefined as ReturnType<typeof setTimeout> | undefined }));
  const look = useCallback(() => {
    clearTimeout(clock.timer);
    if (!clock.asked || document.visibilityState === 'hidden') return;
    for (const r of clock.open) {
      const lost = r.at + READ_LOST_MS - Date.now();
      if (lost > 0) { clock.timer = setTimeout(look, lost); return; }
      clock.open.delete(r);
    }
    const left = clock.now ? 0 : clock.last + Math.max(READ_MS, (clock.bytes / READ_BYTES) * 1000) - Date.now();
    if (left > 0) { clock.timer = setTimeout(look, left); return; }
    clock.asked = clock.now = false; clock.last = Date.now(); clock.bytes = 0;
    setTurn((n) => n + 1);
  }, [clock]);
  const reading = useCallback(<T,>(read: Promise<T>, bytes: (got: T) => number): Promise<T> => {
    const one = { at: Date.now() };
    clock.open.add(one);
    const done = (n: number) => { clock.open.delete(one); clock.bytes += n; look(); };
    read.then((got) => done(bytes(got)), () => done(0));
    return read;
  }, [clock, look]);
  const told = useRef([changed, mark, since]);
  useEffect(() => {
    const now = [changed, mark, since];
    if (now.every((v, i) => v === told.current[i])) return;
    if (since !== told.current[2]) clock.now = true;
    told.current = now;
    clock.asked = true;
    look();
  }, [changed, mark, since, clock, look]);
  useEffect(() => {
    document.addEventListener('visibilitychange', look);
    return () => { document.removeEventListener('visibilitychange', look); clearTimeout(clock.timer); clock.asked = false; };
  }, [clock, look]);
  return { turn, reading };
}

export const diffBytes = (d: DiffSource): number => (typeof d === 'string' ? d : d.diff).length;
export const listBytes = (l: readonly FileItem[]): number => l.reduce((n, f) => n + f.name.length + 8, 0);
