// Asking the window to show a panel from outside it (the command palette, This device): the request waits until the window is
// there to take it, so it survives the navigation back to the window.
// `zoom`: the pane then fills the window (the title bar's map button).
export interface PanelRequest { panel: string; zoom?: boolean }
let pending: PanelRequest | undefined;
const listeners = new Set<() => void>();

export function requestPanel(panel: string, zoom = false) {
  pending = { panel, ...(zoom ? { zoom } : {}) };
  listeners.forEach((l) => l());
}
export function takePanelRequest(): PanelRequest | undefined {
  const p = pending;
  pending = undefined;
  return p;
}
export const subscribePanelRequests = (l: () => void) => { listeners.add(l); return () => { listeners.delete(l); }; };

// The same for the project the window shows (the command palette's "Project: ...").
let pendingProject: string | undefined;
const projectListeners = new Set<() => void>();
export function requestProject(id: string) {
  pendingProject = id;
  projectListeners.forEach((l) => l());
}
export function takeProjectRequest(): string | undefined {
  const p = pendingProject;
  pendingProject = undefined;
  return p;
}
export const subscribeProjectRequests = (l: () => void) => { projectListeners.add(l); return () => { projectListeners.delete(l); }; };

// The same for a tool pane (Terminal, Changes, Files, File manager) asked for from outside the window (the command palette, a terminal
// that was just started): which tool, and for which agent when the caller knows it. `wait` holds the request until that agent is in the
// fleet (a terminal started a moment ago is not there yet).
export interface ToolRequest { panel: string; agent?: string; wait?: boolean }
let pendingTools: ToolRequest[] = [];
const toolListeners = new Set<() => void>();
export function requestTool(req: ToolRequest) {
  pendingTools = [...pendingTools, req].slice(-8);
  toolListeners.forEach((l) => l());
}
export function takeToolRequests(): ToolRequest[] {
  const r = pendingTools;
  pendingTools = [];
  return r;
}
export const subscribeToolRequests = (l: () => void) => { toolListeners.add(l); return () => { toolListeners.delete(l); }; };

// The map panel's 3D Office asked for from outside the window (the title bar's map button): the map opens on the office, or turns to it
// when it is already open.
let officeWanted = false;
const officeListeners = new Set<() => void>();
export function requestOffice() {
  officeWanted = true;
  officeListeners.forEach((l) => l());
}
export function takeOfficeRequest(): boolean {
  const w = officeWanted;
  officeWanted = false;
  return w;
}
export const subscribeOfficeRequests = (l: () => void) => { officeListeners.add(l); return () => { officeListeners.delete(l); }; };

// t-3703: a place of the window shell asked for from outside it (a notification's click, the palette's Home): which place, and the item in
// it (a request in Needs you, an agent in Agents). Only a window that draws the shell takes it.
export interface PlaceRequest { place: string; item?: string; section?: string; replace?: boolean }
let pendingPlace: PlaceRequest | undefined;
const placeListeners = new Set<() => void>();
export function requestPlace(place: string, item?: string, options?: Pick<PlaceRequest, 'section' | 'replace'>) {
  pendingPlace = { place, ...(item === undefined ? {} : { item }), ...options };
  placeListeners.forEach((l) => l());
}
export function takePlaceRequest(): PlaceRequest | undefined {
  const p = pendingPlace;
  pendingPlace = undefined;
  return p;
}
export const subscribePlaceRequests = (l: () => void) => { placeListeners.add(l); return () => { placeListeners.delete(l); }; };

// t-17929: the list of agents by what they do, idle ones first, in the shell's second area (what the ring above Health opens), asked for
// from outside it: the line and the notification that several agents are idle.
let agentsWanted = false;
const agentsListeners = new Set<() => void>();
export function requestFleetSide() {
  agentsWanted = true;
  agentsListeners.forEach((l) => l());
}
export function takeFleetSideRequest(): boolean {
  const w = agentsWanted;
  agentsWanted = false;
  return w;
}
export const subscribeFleetSideRequests = (l: () => void) => { agentsListeners.add(l); return () => { agentsListeners.delete(l); }; };
