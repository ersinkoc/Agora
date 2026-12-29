// Choice identifiers only: no artwork or emoji data enters the default Logo path.
import { CHARACTER_IDS, type CharacterId } from './ids';

export const PICKER_CHARACTERS = Object.freeze(['visor', 'pilot', 'scout', 'orb', 'console', 'spark', 'goggles', 'compass', 'parachute', 'toolbox', 'watering-can', 'boomerang', 'snail', 'mushroom', 'balloon', 'sailboat', 'crab', 'whale', 'cat', 'acorn', 'cloud', 'sock', 'cactus', 'lantern'] as const);
export type PickerCharacter = typeof PICKER_CHARACTERS[number];
export type AgentChoice = `character:${PickerCharacter | 'kind'}` | `emoji:${CharacterId}`;
const choices: ReadonlySet<string> = new Set([
  'character:kind', ...PICKER_CHARACTERS.map(id => `character:${id}`), ...CHARACTER_IDS.map(id => `emoji:${id}`),
]);
export const isAgentChoice = (id: unknown): id is AgentChoice => typeof id === 'string' && choices.has(id);
