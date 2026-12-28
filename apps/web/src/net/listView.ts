// How the Agents list draws its agents, chosen in the list itself (docs/ux/agent-cards.md section 8) and kept on this device. It has a key of
// its own beside the card designs', because an older window that saves the designs drops what it does not know.
import { choiceStore } from './machineColour';

export const LIST_VIEW_KEY = 'fleet.listView.v1';
export const VIEWS = ['line', 'card', 'detail'] as const;
export type View = (typeof VIEWS)[number];
/** `design`: the person's own card designs, Classic among them. */
export type ListView = View | 'design';
interface Stored { v: 1; view?: ListView; /** Agents at work are drawn in Detailed, whatever the view. */ working?: true }

const isView = (v: unknown): v is ListView => v === 'design' || VIEWS.includes(v as View);

/** Reads a stored value, `{ v: 1, view, working }`; a view this window does not know is none, so the list falls back to its default. */
export function parseListView(text: string | null | undefined): Stored {
  try {
    const data = JSON.parse(text ?? '') as { v?: unknown; view?: unknown; working?: unknown } | null;
    if (data?.v === 1) return { v: 1, ...(isView(data.view) ? { view: data.view } : {}), ...(data.working === true ? { working: true } : {}) };
  } catch { /* Missing or malformed. */ }
  return { v: 1 };
}

const store = choiceStore<Stored>(LIST_VIEW_KEY, parseListView);

/** What the designs say of a person: only one who chose a design keeps the list as it was. */
export interface DesignChoice { selected: string; byState?: object; targets?: object }
const chosen = (d: DesignChoice) => d.selected !== 'classic' || !!Object.keys(d.byState ?? {}).length || !!Object.keys(d.targets ?? {}).length;

export const viewFor = (stored: ListView | undefined, designs: DesignChoice): ListView => stored ?? (chosen(designs) ? 'design' : 'card');
export const useListView = (designs: DesignChoice): ListView => viewFor(store.use().view, designs);
export const chooseListView = (view: ListView): void => store.set({ ...store.get(), view });
/** Before one agent, project or machine is given a design of its own: the list stays in the view it shows, also for who never chose one. */
export const keepListView = (designs: DesignChoice): void => { if (!store.get().view) chooseListView(viewFor(undefined, designs)); };
/** The views that draw such an agent in its own design; Line keeps every agent on its one line. */
export const drawsOwnDesign = (view: ListView): boolean => view === 'card' || view === 'detail';
/** Whether agents at work are drawn in Detailed in the other views. The person's own card designs are never drawn over. */
export const useWorkingDetail = (): boolean => !!store.use().working;
export const chooseWorkingDetail = (on: boolean): void => store.set({ v: 1, ...(store.get().view ? { view: store.get().view } : {}), ...(on ? { working: true } : {}) });
/** The view one agent is drawn in. */
export const rowView = (view: ListView, working: boolean, state: string): ListView => view !== 'design' && working && state === 'working' ? 'detail' : view;
