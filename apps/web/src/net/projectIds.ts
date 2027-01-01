import knownMoves from '../../../../fixtures/project-moves.json';
import { foldProjectSpelling as foldRemoteSpelling } from './projectSpelling';

const moves = new Map(Object.entries(knownMoves));

// t-18968: lists compare each project with each agent at every change, and the answer for an id never changes: it is remembered. Ids come
// from the machines, so what is remembered has an end, and then begins anew.
export const REMEMBERED_IDS = 1000;
const folds = new Map<string, string>();
/** F518909: the ids name a person's projects, so they go with their session. */
export const forgetFoldedIds = (): void => folds.clear();

/** ADR-0189: browser settings follow a repository move and keep the original project's root commit. */
export function foldProjectId(id: string): string {
  let folded = folds.get(id);
  if (folded === undefined) {
    if (folds.size >= REMEMBERED_IDS) folds.clear();
    folds.set(id, (folded = fold(id)));
  }
  return folded;
}

function fold(id: string): string {
  const folded = foldRemoteSpelling(id);
  const hash = folded.lastIndexOf('#');
  if (hash < 0) return folded;
  const remote = folded.slice(0, hash);
  let current = remote;
  for (let step = 0; step <= moves.size; step++) {
    const next = moves.get(current);
    if (!next) break;
    current = next;
  }
  return current === remote ? folded : current + folded.slice(hash);
}

/** Within one saved value, the current spelling wins over a former spelling. */
export function foldProjectEntries<T>(
  entries: Iterable<readonly [string, T]>,
  keyOf: (id: string) => string = foldProjectId,
): Map<string, T> {
  const result = new Map<string, T>();
  for (const [id, value] of entries) {
    const key = keyOf(id);
    if (id === key || !result.has(key)) result.set(key, value);
  }
  return result;
}
