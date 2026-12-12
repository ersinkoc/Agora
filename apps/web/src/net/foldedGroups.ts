// The groups the person folded in the Agents list, kept on this device (docs/ux/sidebar-projects.md, "What is kept where"), so a project
// stays folded after another place, a folded side area or a reload. A key is the list's own for a group: a project's, a machine's, a
// kind's or a state's. Only folded groups are kept, so a new one opens as it always did.
import { choiceStore } from './machineColour';

export const FOLDED_GROUPS_KEY = 'agora.agentsList.folded.v1';
const MAX_FOLDED = 256;
/** A project's id (a remote, a path and a commit) can be long. */
const MAX_KEY = 1100;

/** Reads a stored value, `{ v: 1, folded: [<key>] }`; anything it does not know is left out. */
export function parseFolded(text: string | null | undefined): readonly string[] {
  if (!text) return [];
  try {
    const v = JSON.parse(text) as { v?: unknown; folded?: unknown } | null;
    if (v?.v !== 1 || !Array.isArray(v.folded)) return [];
    return [...new Set(v.folded.filter((k): k is string => typeof k === 'string' && k.length > 0 && k.length <= MAX_KEY))].slice(-MAX_FOLDED);
  } catch { return []; }
}

interface Folded { v: 1; folded: readonly string[] }
const store = choiceStore<Folded>(FOLDED_GROUPS_KEY, (text) => ({ v: 1, folded: parseFolded(text) }));

export const useFoldedGroups = (): readonly string[] => store.use().folded;

/** Folds a group, or opens a folded one. The oldest folds are forgotten past the limit. */
export function toggleFolded(key: string): void {
  const { folded } = store.get();
  store.set({ v: 1, folded: folded.includes(key) ? folded.filter((k) => k !== key) : [...folded, key].slice(-MAX_FOLDED) });
}

/** Only for tests: every group open, as on a new device. */
export const unfoldAll = (): void => store.set({ v: 1, folded: [] });
