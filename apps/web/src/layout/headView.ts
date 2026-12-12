import { choiceStore } from '../net/machineColour';

// what a pane's head card says first, the agent (as it always did) or its project in large type, so the project a
// command goes to is read at a glance. One choice for every pane of this device: a pane left on the other view would be the one typed
// into by mistake.
export type HeadView = 'agent' | 'project';
export const HEAD_VIEW_KEY = 'agora.paneHead.v1';

const store = choiceStore<HeadView>(HEAD_VIEW_KEY, (text) => (text === '"project"' ? 'project' : 'agent'));
export const useHeadView = store.use;
export const setHeadView = store.set;
