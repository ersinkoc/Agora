// ADR-0113 amendment (t-571): a colour per project, decided like the machines' (machineColour.ts): the same palette and hash, collision
// free over the projects a window knows, chosen per device. A project's id is the same on every machine (its Git remote and root
// commit, or its portable id), so every checkout and worktree of one project share the colour.
import { useMemo } from 'react';
import { stampFrameColour } from './frameColourAt';
import { assignColours, choiceStore, parseChoices, withChoice, type MachineColour } from './machineColour';
import { foldProjectEntries, foldProjectId } from './projectIds';

/** The colours chosen on this device: `{ v: 1, projects: { <project id>: <colour> } }`. */
export interface ProjectColours { v: 1; projects: Record<string, MachineColour> }
export const PROJECT_COLOURS_KEY = 'agora.projectColours.v1';

/** Reads a stored value; anything it does not know is left out. A project id (a remote, a path and a commit) can be long. */
export function parseProjectColours(text: string | null | undefined): ProjectColours {
  return { v: 1, projects: parseChoices(text, 'projects', 1024) };
}

const store = choiceStore(PROJECT_COLOURS_KEY, parseProjectColours);
export const watchProjectColours = store.watch;

/**
 * The colours of the projects a window knows: the chosen ones first, then the others in code point order, each its hash colour or the
 * next free one (shared vectors: schema/fixtures/project-colour/vectors.json).
 */
export function assignProjectColours(projectIds: readonly string[], colours: ProjectColours = store.get()): Map<string, MachineColour> {
  const folded = foldProjectEntries(Object.entries(colours.projects));
  const choices = Object.create(null) as Record<string, MachineColour>;
  for (const id of projectIds) {
    const colour = folded.get(foldProjectId(id));
    if (colour) choices[id] = colour;
  }
  return assignColours(projectIds, choices);
}

/**
 * The projects a window colours: those its agents work in (the hub's project id, the same on every machine), once each. Agents without
 * one (a folder outside any project) take no colour. The terminal client takes the same set from its snapshot's agents.
 */
export function knownProjectIds(agents: readonly { projectId?: string }[]): string[] {
  const ids = new Set<string>();
  for (const a of agents) if (a.projectId) ids.add(foldProjectId(a.projectId));
  return [...ids];
}

/**
 * A project's colour in this window, or none: with fewer than two projects a colour would tell nothing apart, so none is shown. The
 * Agents list, its Project headings and an agent's header all ask this one function, so they always agree.
 */
export function useProjectColourOf(agents: readonly { projectId?: string }[]): (projectId: string | undefined) => MachineColour | undefined {
  const chosen = useProjectColours();
  const ids = knownProjectIds(agents);
  const key = ids.join('\u0000');
  return useMemo(() => {
    if (ids.length < 2) return () => undefined;
    const colours = assignProjectColours(ids, chosen);
    return (projectId: string | undefined) => (projectId ? colours.get(foldProjectId(projectId)) : undefined);
  }, [key, chosen]);
}

/** Chooses a project's colour on this device (every choice is kept, like a machine's); none is its automatic one again. */
export function chooseProjectColour(projectId: string, colour: MachineColour | undefined): void {
  const id = foldProjectId(projectId);
  stampFrameColour('projects', id);
  store.set({ v: 1, projects: withChoice(store.latest().projects, id, colour) });
}

/** The project colours chosen on this device, and what replaces them when a sync with the hub settles (frameColoursSync.ts). */
export const projectColourChoices = (): Readonly<Record<string, MachineColour>> => store.latest().projects;
export const setProjectColourChoices = (projects: Record<string, MachineColour>): void => store.set({ v: 1, projects });
export const subscribeProjectColours = store.subscribe;

/** The project colours chosen on this device, kept current. */
export function useProjectColours(): ProjectColours {
  return store.use();
}

/** Whether a person chose this project's colour here. */
export const hasProjectColour = (projectId: string): boolean => foldProjectId(projectId) in store.get().projects;
