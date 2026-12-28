export type { AgentCharacter, CharacterId } from './catalog';

/** Load the artwork only after a character/emoji view needs it; the default logo path stays unchanged. */
export const loadCharacters = () => import('./catalog');
