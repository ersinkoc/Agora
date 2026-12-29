// How the head of a group in the Agents list looks (a machine, a project, a kind of agent, a state): as always, or as a card in the
// group's colour. Kept on this device under a key of its own: an older window that saves the card designs would drop a field it does
// not know.
import { GROUP_BYS, type GroupBy } from './fleet';
import { assignColours, choiceStore, parseChoices, withChoice, type MachineColour } from './machineColour';

export const TITLE_LOOKS = ['tint', 'card', 'solid', 'line'] as const;
/** `classic` is the head without a card. */
export type TitleLook = 'classic' | (typeof TITLE_LOOKS)[number];
export const LOOKS: readonly TitleLook[] = ['classic', ...TITLE_LOOKS];
/** What a look is called; a head without a card is "Off". */
export const LOOK_WORD: Record<TitleLook, string> = { classic: 'cards-title-off', tint: 'cards-title-tint', card: 'cards-title-card', solid: 'cards-title-solid', line: 'cards-title-line' };
/** `all` is every grouping's look, `byGroup` a grouping's own, `kindColours` and `stateColours` the colours chosen for kinds of agent and
 *  for states. A machine's and a project's colour stay in their own stores (machineColour.ts, projectColour.ts); a state without a choice
 *  has the colour of its mark. */
export interface GroupTitles { v: 1; all: TitleLook; byGroup: Partial<Record<GroupBy, TitleLook>>; kindColours: Record<string, MachineColour>; stateColours: Record<string, MachineColour> }
export const GROUP_TITLES_KEY = 'fleet.groupTitles.v1';

const known = (look: unknown): look is TitleLook => look === 'classic' || (TITLE_LOOKS as readonly unknown[]).includes(look);

/** Reads a stored value; anything it does not know is left out. */
export function parseGroupTitles(text: string | null | undefined): GroupTitles {
  const out: GroupTitles = { v: 1, all: 'classic', byGroup: {}, kindColours: parseChoices(text, 'kindColours', 256), stateColours: parseChoices(text, 'stateColours', 32) };
  try {
    const v = JSON.parse(text || '{}') as { v?: unknown; all?: unknown; byGroup?: Record<string, unknown> } | null;
    if (v?.v !== 1) return out;
    if (known(v.all)) out.all = v.all;
    for (const by of GROUP_BYS) {
      const look = v.byGroup?.[by];
      if (known(look)) out.byGroup[by] = look;
    }
  } catch { /* none chosen */ }
  return out;
}

const store = choiceStore(GROUP_TITLES_KEY, parseGroupTitles);
export const useGroupTitles = (): GroupTitles => store.use();
export const titleLook = (titles: GroupTitles, by: GroupBy): TitleLook => titles.byGroup[by] ?? titles.all;

export const chooseTitleLook = (all: TitleLook): void => store.set({ ...store.latest(), all });
/** A grouping's own look; none, and it has the look of all again. */
export function chooseGroupLook(by: GroupBy, look: TitleLook | undefined): void {
  const now = store.latest();
  const byGroup = { ...now.byGroup };
  if (look) byGroup[by] = look;
  else delete byGroup[by];
  store.set({ ...now, byGroup });
}
/** The look for what the list shows now: a grouping with a look of its own takes it, else every grouping does, so a choice always shows. */
export function chooseShownLook(by: GroupBy, look: TitleLook): void {
  if (store.latest().byGroup[by]) chooseGroupLook(by, look);
  else chooseTitleLook(look);
}
/** Chooses the colour of a kind's or a state's head; none is its automatic one again. */
export function chooseHeadColour(of: 'kindColours' | 'stateColours', key: string, colour: MachineColour | undefined): void {
  const now = store.latest();
  store.set({ ...now, [of]: withChoice(now[of], key, colour) });
}

/** The colours of the kinds a window knows, no two alike while the palette lasts, as machines and projects have theirs. */
export const kindColours = (kinds: readonly string[], titles: GroupTitles): Map<string, MachineColour> =>
  assignColours(kinds.filter(Boolean), titles.kindColours);
