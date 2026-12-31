// Agent families have their own bounded device preference, so short-lived agents never evict project folds.
import { choiceStore } from './machineColour';
import { parseFolded } from './foldedGroups';

export const HELPER_FOLDS_KEY = 'agora.agentsList.helperFolds.v1';
const MAX_HELPER_FOLDS = 256;
const store = choiceStore(HELPER_FOLDS_KEY, text => ({ v: 1, folded: parseFolded(text).filter(key => key.startsWith('~helper:')) }));
export const useHelperFolds = (): readonly string[] => store.use().folded;
export function toggleHelperFold(key: string): void {
  if (!key.startsWith('~helper:')) return;
  const { folded } = store.get();
  store.set({ v: 1, folded: folded.includes(key) ? folded.filter(k => k !== key) : [...folded, key].slice(-MAX_HELPER_FOLDS) });
}
/** Only for tests: every family open. */
export const unfoldHelpers = (): void => store.set({ v: 1, folded: [] });
