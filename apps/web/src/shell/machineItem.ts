// ADR-0024 Amendment C (S3): the Machines place's item, one format for the place, its address and the Machines page. Pure.
//   (none)              All machines, on Health
//   plans | map         All machines, on that tab (a machine with that id wins: the place passes the ids it knows)
//   <id>[/<part>]       a machine, on a part of its details (Overview when none is named)
// The address keeps the machine's id as one encoded part (`#/machines/<id>/<part>`), so an id holding '/' reads back whole.

/** The parts of one machine's details, each a tab of the Machines place; the old Manage page shows them all. */
export type MachinePart = 'overview' | 'updates' | 'permissions' | 'settings';
export const MACHINE_PARTS: readonly MachinePart[] = ['overview', 'updates', 'permissions', 'settings'];
/** Each part's tab word (its Fluent key), the same in the window's Machines place and on the phone's Machines page. */
export const MACHINE_PART_KEYS: Record<MachinePart, string> = { overview: 'machine-tab-overview', updates: 'machine-tab-updates', permissions: 'machine-tab-permissions', settings: 'machine-tab-settings' };
/** All machines' tabs: Health first; each is the place's item alone. */
export type AllMachinesTab = 'health' | 'plans' | 'jobs' | 'updates' | 'map';
export const ALL_MACHINES_TABS: readonly AllMachinesTab[] = ['health', 'plans', 'jobs', 'updates', 'map'];
export const ALL_MACHINES_TAB_KEYS: Record<AllMachinesTab, string> = { health: 'machine-list-all', plans: 'shell-usage-plans', jobs: 'machine-jobs-title', updates: 'machine-tab-updates', map: 'map-panel' };
// Published path items keep their meaning. New fleet pages use a query on the root, so a machine named jobs or updates remains a machine.
const ITEM_TABS: readonly string[] = ['health', 'plans', 'map'];
export type MachinesFleetPage = 'jobs' | 'updates';
export const machinesFleetPage = (section: string | undefined): MachinesFleetPage | undefined => section === 'jobs' || section === 'updates' ? section : undefined;
export const machinesFleetHash = (page: MachinesFleetPage) => `#/machines?view=${page}`;
/** All five fleet destinations, shared by the phone's list pages and its existing flat-map frame. */
export const machinesTabHash = (page: AllMachinesTab): string => page === 'health' ? '#/machines' : page === 'jobs' || page === 'updates' ? machinesFleetHash(page) : `#/machines/${page}`;
export const machinesFleetPageOfHash = (hash: string): MachinesFleetPage | undefined => machinesFleetPage(/^#\/machines\?view=(jobs|updates)$/.exec(hash)?.[1]);

export interface MachineAt { id?: string; part: MachinePart; all?: AllMachinesTab }

/** What a Machines item names. An item that is one of All machines' tabs (and no machine's id among `ids`) is that tab. */
export function machineItem(item: string | undefined, ids: readonly string[] = [], section?: string): MachineAt {
  if (!item) return { part: 'overview', all: machinesFleetPage(section) ?? 'health' };
  if (ITEM_TABS.includes(item) && !ids.includes(item)) return { part: 'overview', all: item as AllMachinesTab };
  const cut = item.lastIndexOf('/');
  const part = cut > 0 ? item.slice(cut + 1) : '';
  return (MACHINE_PARTS as readonly string[]).includes(part) ? { id: item.slice(0, cut), part: part as MachinePart } : { id: item, part: 'overview' };
}

/** A machine's item on one part of its details. */
export const machineItemOf = (id: string, part: MachinePart): string => (part === 'overview' ? id : `${id}/${part}`);

/** The parts of a Machines item's address after `#/machines`: the machine's id whole, then its part; or the tab alone. */
export function machineAddressParts(item: string | undefined): string[] {
  const at = machineItem(item);
  if (at.id === undefined) return at.all === undefined || at.all === 'health' ? [] : [at.all];
  return at.part === 'overview' ? [at.id] : [at.id, at.part];
}
