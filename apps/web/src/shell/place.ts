// The window shell (t-3703, docs/ux/mockups/2026-12-shell): an icon bar of places on the far left, a second area whose content follows
// the chosen place, and the main area that shows what is chosen there. A place is plain data plus two drawings; the shell (Shell.tsx)
// draws the bar from the list in places.tsx (each place has a module of its own beside it) and gives every place the same props. Pure types, so a place is written and tested alone.
import type { MachinePart } from './machineItem';
import type { ComponentType, ReactNode } from 'react';
import type { IconName } from '../components/Icon';
import type { HostActions } from '../layout/builtinPanels';
import type { PanelSources, PanelState } from '../layout/panels';
import type { GroupBy } from '../net/fleet';
import type { MessageModel } from '../net/view';

/** The places, in the bar's order (Settings sits at the bar's foot). */
/** Projects' item for All projects: every board, the boards other people write included, as the side panel lists them. */
export const ALL_BOARDS = '*';

export type PlaceId = 'home' | 'agents' | 'board' | 'chat' | 'usage' | 'machines' | 'office' | 'settings';

/** Where the window is: a place and, in it, the item the second area chose (an agent's key, a project id, a settings section, …). */
export interface ShellNav {
  readonly place: PlaceId;
  readonly item?: string;
  readonly section?: string;
  /** Go to a place, and to an item in it (undefined keeps none chosen). `replace` for the place's own choice (the item it opens on when
   *  none was chosen): its address then takes the place of the one before instead of adding a step to Back (ADR-0024 Amendment C, S2). */
  readonly go: (place: PlaceId, item?: string, replace?: boolean, section?: string) => void;
}

/** What only the window can draw for a place: the panes (Agents' main area), a built-in panel by id, the Agents list. */
export interface MachineListLayout {
  readonly head: (fleetAction: ReactNode, addAction?: ReactNode) => ReactNode;
  /** Read the existing per-machine agent program views only while the Updates page is open. */
  readonly updates?: boolean;
  readonly agentsAction?: ReactNode;
  readonly openMachine?: (id: string, part: MachinePart) => void;
  readonly body?: (controls: (id: string, where: 'row' | 'expanded') => ReactNode, updates?: ReactNode, now?: number) => ReactNode;
}

export interface ShellHost {
  /** The window's panes (terminals, conversations, tools), drawn only while Agents is the place. */
  readonly workspace: () => ReactNode;
  /** A built-in panel's drawing (`map`, `approvals`, …), as a pane would show it but without the pane bar. */
  readonly panel: (id: string) => ReactNode;
  /** The Agents list grouped one way, with the window's selection and its actions. */
  readonly agentList: (by: GroupBy) => ReactNode;
  /** Opens the shared Add project dialog owned by the Agents list (`t-17932`); undefined for a watching window. */
  readonly addProject?: () => void;
  /** The Settings place's seam: the sections this window offers, the devices waiting, one section drawn; undefined where the window has none. */
  readonly settings?: SettingsHost;
  /** The Agents list's project filter (empty for every project) and choosing one, for the breadcrumb's middle part (t-3845). */
  readonly project?: { readonly id: string; readonly choose: (id: string) => void };
  /** While the link is not live: since when (epoch ms), so the offline card can say how old the view is (t-4151). */
  readonly offlineSince?: number;
  /** Every Team chat message the window holds (at most 50), newest first, for the Team chat place; `state.messages` is the 5 newest (t-4360). */
  readonly heldMessages?: readonly MessageModel[];
  /** ADR-0024 Amendment C (S3): one part of a machine's details as the old Manage page draws it, with its dialogs (update, restart,
   *  forget, rename, take-over); with no machine, the lines about every machine that All machines shows above its tabs (Update all, the
   *  release, requests to join, standby). Undefined where the window has none. */
  readonly updateAllAgents?: ReactNode;
  readonly machine?: (id: string | undefined, part: MachinePart) => ReactNode;
  /** All machines shares the existing action dialogs while the place draws its header and rows. */
  readonly machineList?: (layout: MachineListLayout) => ReactNode;
}

/** One part of the header's breadcrumb after the place's name (t-3845): its words and, for every part but the last, where it leads. */
export interface Crumb {
  readonly label: string;
  readonly go?: () => void;
}

/** Every place's drawings get the same props: read-only state, the window's reads and actions (as a pane's panel gets them), where the
 *  window is, and the host's drawings. */
export interface PlaceProps {
  readonly state: PanelState;
  readonly sources: PanelSources;
  readonly actions: HostActions;
  readonly nav: ShellNav;
  readonly host: ShellHost;
}

export interface Place {
  readonly id: PlaceId;
  readonly icon: IconName;
  /** The Fluent key of its name, shown under the icon (or as its hover name in the icons-only bar) and as the second area's title. */
  readonly labelKey: string;
  /** A shorter name for under the bar's icon, where the full one does not fit the bar's 76 px in a longer language (the hover name and the
   *  accessible name stay the full one). */
  readonly shortKey?: string;
  /** The badge on its icon; 0 or undefined shows none. */
  readonly count?: (state: PanelState) => number | undefined;
  /** The badge as a hook, in place of `count`, where the number needs a React context (Usage reads the quota). The bar calls it on every
   *  render, in its fixed order of places. */
  readonly useCount?: (state: PanelState) => number | undefined;
  /** How the badge reads: `needs` in the needs-you colour, `warn` a warning mark instead of a number, else plain. */
  readonly tone?: 'needs' | 'warn';
  /** Drawn at the bar's foot (Settings). */
  readonly foot?: boolean;
  /** The chosen item's name for the header's breadcrumb (an agent's, a project's); undefined shows the place alone. */
  readonly itemLabel?: (state: PanelState, item: string) => string | undefined;
  /** The breadcrumb after the place's name, where a place has more than the item to say (t-3845: Agents' project, then its agent), in
   *  place of `itemLabel`; and what a click on the place's own name does besides going there (`leave`, Agents clears its filter). */
  readonly trail?: (p: PlaceProps) => readonly Crumb[];
  readonly leave?: (p: PlaceProps) => void;
  /** The place's own live fact in the status bar, after the machines (t-3845: Usage's plan nearest its limit); it draws nothing while
   *  there is nothing to say. A hook-using component, drawn on every render in the fixed order of places. */
  readonly Status?: ComponentType<PlaceProps>;
  /** The second area; a place without one gives the main area the room (Office). */
  readonly Second?: ComponentType<PlaceProps>;
  /** t-5470: true while its second area would hold nothing (Needs you with nothing waiting): the shell then draws none, as if folded, and
   *  the saved fold is not touched. */
  readonly empty?: (state: PanelState) => boolean;
  readonly Main: ComponentType<PlaceProps>;
}

/** What the Settings place needs from the window (agent-199's seam): which sections this window can offer, how many devices wait to be let
 *  in (marked on Devices), and one section drawn as its own page. */
export interface SettingsHost {
  readonly reach: import('./places/settings/sections').SettingsReach;
  readonly waiting: number;
  readonly openUpdates?: () => void;
  readonly openFlow?: () => void;
  readonly draw: (section: string) => ReactNode;
}
