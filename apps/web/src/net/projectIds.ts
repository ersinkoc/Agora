import knownMoves from '../../../../fixtures/project-moves.json';
import { foldProjectId as foldRemoteSpelling } from '../terminal/typingGrant';

const moves = new Map(Object.entries(knownMoves));

/** ADR-0189: browser settings follow a repository move and keep the original project's root commit. */
export function foldProjectId(id: string): string {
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
