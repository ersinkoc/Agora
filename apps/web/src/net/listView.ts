// How the Agents list draws its agents, chosen in the list itself (docs/ux/agent-cards.md section 8) and kept on this device. It has a key of
// its own beside the card designs', because an older window that saves the designs drops what it does not know.
import { choiceStore } from './machineColour';

export const LIST_VIEW_KEY = 'fleet.listView.v1';
export const VIEWS = ['line', 'card'] as const;
export type View = (typeof VIEWS)[number];
/** `design`: the person's own card designs, Classic among them. */
export type ListView = View | 'design';
interface Stored { v: 1; view?: ListView }

const isView = (v: unknown): v is ListView => v === 'design' || VIEWS.includes(v as View);

/** Reads a stored value, `{ v: 1, view }`; a view this window does not know is none, so the list falls back to its default. */
export function parseListView(text: string | null | undefined): Stored {
  try {
    const data = JSON.parse(text ?? '') as { v?: unknown; view?: unknown } | null;
    if (data?.v === 1 && isView(data.view)) return { v: 1, view: data.view };
  } catch { /* Missing or malformed. */ }
  return { v: 1 };
}

const store = choiceStore<Stored>(LIST_VIEW_KEY, parseListView);

/** What the designs say of a person: only one who chose a design keeps the list as it was. */
export interface DesignChoice { selected: string; byState?: object; targets?: object }
const chosen = (d: DesignChoice) => d.selected !== 'classic' || !!Object.keys(d.byState ?? {}).length || !!Object.keys(d.targets ?? {}).length;

export const viewFor = (stored: ListView | undefined, designs: DesignChoice): ListView => stored ?? (chosen(designs) ? 'design' : 'card');
export const useListView = (designs: DesignChoice): ListView => viewFor(store.use().view, designs);
export const chooseListView = (view: ListView): void => store.set({ v: 1, view });
