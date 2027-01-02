// t-17930: which agents finished and stand idle, for the one line that tells the person (pure). The sound at the end of a turn comes at
// once (net/finished.ts); this one waits, so an agent another agent wakes at once makes no noise.
//
// An agent is told of once for each time it stops: this window saw it working and then at rest, it has been so for `IDLE_WAIT_MS`, and
// nothing waits for it: no job of its own, no helper of its own at work, no program of it that still computes (t-19505), no
// unread message (these two for `UNREAD_WAIT_MS` at most, so a message that never reaches it, or a server it left on, does not hide it for
// ever). What waited and is over starts the wait again, since it mostly wakes the agent. Never told:
// a helper (its starter gets its end), one the person looked at since, one that waits for the person, ended or failed, and what a window
// finds at its first look, after a link that came back or on a machine that was away.
import type { AgentTileModel } from '../model';
import { fleetPart } from './fleet';

export const IDLE_WAIT_MS = 120_000;
export const UNREAD_WAIT_MS = 600_000;

/** `at`: when it stopped. `quiet`: since when nothing it waited for ended. `work`, `mail`: what held it back at the last look. `since`: its
 *  machine's time of the stop, to know a later one this window did not see begin (the computer slept). */
export interface Rest { readonly at: number; readonly quiet: number; readonly work: boolean; readonly mail: boolean; readonly busy?: boolean; readonly since?: number }
const SINCE_SLACK_MS = 5_000;
export interface IdleBook { readonly rests: ReadonlyMap<string, Rest>; readonly away: ReadonlySet<string> }
export const NO_RESTS: IdleBook = { rests: new Map(), away: new Set() };

/** One look at the fleet. `finished`: who came to rest since the last look (none when that look is not to be trusted); `seen`: whether the
 *  person looked at the agent since it stopped; `openAt`: before this nothing may be said, and who is due waits in the book, asked the same
 *  questions again. `nextAt`: when to look again though nothing changes. */
export function idleStep(book: IdleBook, agents: readonly AgentTileModel[], finished: readonly string[], now: number,
  seen: (a: AgentTileModel) => boolean, openAt = now): { tell: string[]; book: IdleBook; nextAt?: number } {
  const came = new Set(finished);
  const starters = new Set(agents.filter((a) => a.parentId && !a.closed && a.state === 'working').map((a) => a.parentId));
  const rests = new Map<string, Rest>();
  const tell: string[] = [];
  let nextAt: number | undefined;
  const again = (at: number) => { nextAt = nextAt === undefined ? at : Math.min(nextAt, at); };
  for (const a of agents) {
    const before = book.rests.get(a.id);
    const anew = came.has(a.id) ? !book.away.has(a.id)
      : before?.since !== undefined && a.since !== undefined && a.since > before.since + SINCE_SLACK_MS;
    const had: Rest | undefined = anew ? { at: now, quiet: now, work: false, mail: false, ...(a.since === undefined ? {} : { since: a.since }) } : before;
    if (!had || a.parentId || fleetPart(a) !== 'idle' || seen(a)) continue;
    const work = starters.has(a.id) || !!a.jobs && a.jobs.running + a.jobs.waiting > 0;
    const mail = !!a.unreadMessages, busy = !!a.background;
    // What held it back and is over mostly wakes it: two minutes more. A message that waited its longest is not over, and no reason to wait.
    const quiet = (had.work && !work) || (had.mail && !mail) || (had.busy && !busy) ? now : had.quiet;
    const heldUntil = mail || busy ? had.at + UNREAD_WAIT_MS : now;
    const due = Math.max(quiet + IDLE_WAIT_MS, heldUntil, openAt);
    if (!work && due <= now) { tell.push(a.id); continue; }
    rests.set(a.id, { ...had, quiet, work, mail, busy });
    if (!work) again(due);
  }
  return { tell, book: { rests, away: new Set(agents.filter((a) => a.away).map((a) => a.id)) }, ...(nextAt === undefined ? {} : { nextAt }) };
}
