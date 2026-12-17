import { windowMinutes, type QuotaBar, type QuotaView } from './quota';
import { groupsOf, type GroupWord } from './quotaView';

// ADR-0156 Amendment A (t-10166): "twin readings". One login on several machines shows the same plan window on each, and a window belongs
// to the account, not to the machine, so the same login reports the same reset instant on every machine (real readings: 0 s apart for
// Antigravity, at most 3 s for Codex) and nearly the same percentage. That is evidence, never an identity: nothing here reads an
// account, an email or a hash, only the numbers a window already holds. Pure: the clock is a parameter.
//
// Machines whose readings are twins are folded into one card in the owner's display, automatically, while every pair of them agrees
// now (no memory: when the evidence is lost the cards separate, with a note). The owner's one click "These are one account" is a
// durable statement (an `AccountWord`, `one`) that keeps the fold whatever the readings say; "Not the same account" (`apart`) means
// two machines are never folded together by their readings. It changes nothing but the owner's own display.

/** Reset instants of one window may differ by at most this much between two machines. */
export const TWIN_RESET_MS = 5_000;
/** Two samples compare only when taken within this long of each other; their percentages may then differ by at most `TWIN_PERCENT` points. */
export const TWIN_PERCENT = 5;
export const TWIN_OVERLAP_MS = 120_000;
/** A sample is evidence only while it is this recent: a window-length age (days for a weekly window) is too old to say two machines agree now. */
export const TWIN_MAX_AGE_MS = 6 * 60 * 60_000;
/** A window is idle when its reset instant is this close to "observed plus its full length": it rolls with every reading. */
const IDLE_SLACK_MS = 6 * 60_000;

/** The owner's statement about a set of machines for one tool: `one` (these are one account, whatever the readings say) or `apart` (never fold these together). */
export interface AccountWord { readonly tool: string; readonly machines: readonly string[]; readonly state: 'one' | 'apart'; readonly at: number }

/**
 * Whether a reading can say which window it belongs to: fresh (not stale, not reset), something used, and a reset instant fixed by the
 * account rather than rolling. An idle window (nothing used yet) reports "now plus its length" and moves with every reading, so two
 * different logins would look alike: it neither confirms nor contradicts.
 */
export function isEvidence(b: QuotaBar, now: number): boolean {
  if (b.state !== 'fresh' || b.ageMs > TWIN_MAX_AGE_MS || b.percent === undefined || b.percent <= 0) return false;
  const minutes = windowMinutes(b.window);
  if (minutes === undefined) return false;
  const observedAt = now - b.ageMs;
  return Math.abs(b.resetsAtMs - observedAt - minutes * 60_000) > IDLE_SLACK_MS;
}

/** `twin`: at least one shared evidence window and none that disagrees. `differ`: a shared evidence window disagrees. `none`: no shared evidence window. */
export type PairVerdict = 'twin' | 'differ' | 'none';

export function pairVerdict(a: readonly QuotaBar[], b: readonly QuotaBar[], now: number): PairVerdict {
  let agreed = 0;
  for (const x of a) {
    if (!isEvidence(x, now)) continue;
    const y = b.find((o) => o.window === x.window);
    if (!y || !isEvidence(y, now)) continue;
    if (Math.abs(x.resetsAtMs - y.resetsAtMs) > TWIN_RESET_MS) return 'differ';
    // Equal reset instants alone prove nothing when the two samples were taken far apart: a window counts as agreeing only when both
    // samples were taken within two minutes of each other and their percentages are close.
    if (Math.abs(x.ageMs - y.ageMs) > TWIN_OVERLAP_MS) continue;
    if (Math.abs((x.percent ?? 0) - (y.percent ?? 0)) > TWIN_PERCENT) return 'differ';
    agreed++;
  }
  return agreed > 0 ? 'twin' : 'none';
}

/** The machines the owner has not put in a signed quota group for this tool: a signed group is the owner's own word and is never folded again. */
const ungrouped = (words: readonly GroupWord[], machine: string, tool: string) => groupsOf(words, machine, tool).length === 0;

/** A set of machines of one tool shown as one card. */
export interface Fold {
  readonly tool: string;
  /** Sorted machine ids, two or more: every machine on the card. */
  readonly machines: readonly string[];
  /** The machines the owner confirmed as one account (sorted, empty or two or more). The others joined because their readings agree now and leave when that ends. */
  readonly confirmed: readonly string[];
  /** `owner` when the card holds a confirmed set, else `readings`. */
  readonly source: 'owner' | 'readings';
  /** A pair of the confirmed machines does not agree on their readings now (the card stays folded and says so). */
  readonly differs: boolean;
}

const byPrecedence = (a: AccountWord, b: AccountWord) => b.at - a.at || (wordKey(a) < wordKey(b) ? -1 : wordKey(a) > wordKey(b) ? 1 : 0);

/**
 * The owner's word about one pair, from every word that names both: the latest wins and `apart` wins a tie, so two devices that wrote
 * `one` and `apart` about overlapping sets end the same way and a narrower word leaves the pairs it does not name as they were.
 */
export function pairWord(words: readonly AccountWord[], tool: string, a: string, b: string): 'one' | 'apart' | undefined {
  let best: AccountWord | undefined;
  for (const w of words) {
    if (w.tool !== tool || !w.machines.includes(a) || !w.machines.includes(b)) continue;
    if (!best || w.at > best.at || (w.at === best.at && w.state === 'apart' && best.state !== 'apart')) best = w;
  }
  return best?.state;
}

/**
 * The cards to fold, per tool. Deterministic whatever the order of `words` and machines. First the owner's `one` words, latest first (then
 * by key), claim their machines, each dropping a machine the owner told apart from one already kept. Then every other machine joins the
 * first card of which it is a twin of every machine by readings and not told apart; else it starts a card. A card of two or more folds.
 * Nothing is remembered: when the evidence is lost a joiner leaves; a confirmed pair stays, with a note when its readings differ.
 */
export function foldsOf(view: QuotaView, groups: readonly GroupWord[], words: readonly AccountWord[], now: number): Fold[] {
  const folds: Fold[] = [];
  for (const tool of view.tools) {
    const machines = tool.machines.filter((m) => ungrouped(groups, m.machineId, tool.tool)).sort((x, y) => (x.machineId < y.machineId ? -1 : x.machineId > y.machineId ? 1 : 0));
    const byId = new Map(machines.map((m) => [m.machineId, m]));
    const mine = words.filter((w) => w.tool === tool.tool);
    const apart = (a: string, b: string) => pairWord(mine, tool.tool, a, b) === 'apart';
    const verdict = (a: string, b: string): PairVerdict => pairVerdict(byId.get(a)!.bars, byId.get(b)!.bars, now);
    const clusters: { ids: string[]; confirmed: string[] }[] = [];
    const taken = new Set<string>();
    for (const w of mine.filter((x) => x.state === 'one').sort(byPrecedence)) {
      const kept: string[] = [];
      for (const id of [...w.machines].sort()) {
        if (!byId.has(id) || taken.has(id)) continue;
        if (kept.some((k) => pairWord(mine, tool.tool, k, id) !== 'one')) continue;
        kept.push(id);
      }
      if (kept.length < 2) continue;
      for (const id of kept) taken.add(id);
      clusters.push({ ids: [...kept], confirmed: [...kept] });
    }
    for (const m of machines) {
      if (taken.has(m.machineId)) continue;
      const home = clusters.find((c) => c.ids.every((o) => !apart(o, m.machineId) && verdict(o, m.machineId) === 'twin'));
      if (home) home.ids.push(m.machineId); else clusters.push({ ids: [m.machineId], confirmed: [] });
      taken.add(m.machineId);
    }
    for (const c of clusters) {
      if (c.ids.length < 2) continue;
      const confirmed = [...c.confirmed].sort();
      const differs = confirmed.some((a, i) => confirmed.slice(i + 1).some((b) => verdict(a, b) === 'differ'));
      folds.push({ tool: tool.tool, machines: [...c.ids].sort(), confirmed, source: confirmed.length >= 2 ? 'owner' : 'readings', differs });
    }
  }
  return folds;
}

export const wordKey = (w: Pick<AccountWord, 'tool' | 'machines'>): string => `${w.tool}\u0000${[...w.machines].sort().join('\u0000')}`;
