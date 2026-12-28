// t-11614 slice 2 (M6): where the chat bar is not drawn (the phone), History opens from the agent's ⋯ menu: the menu asks for the agent,
// and the dialog drawn for that agent's conversation, with no button of its own, opens. One ask at a time, as the last reply's. The search
// in the conversation and the list of the person's own questions (t-16198) are asked for in the same way.
type View = 'history' | 'search' | 'questions';
let asking: { view: View; id: string } | undefined;
const listeners = new Set<() => void>();
const change = (to: typeof asking) => { asking = to; listeners.forEach((l) => l()); };
const askFor = (view: View) => ({
  ask(id: string) { change({ view, id }); },
  done() { if (asking?.view === view) change(undefined); },
  get: () => (asking?.view === view ? asking.id : undefined),
  subscribe: (l: () => void) => { listeners.add(l); return () => { listeners.delete(l); }; },
});
export const historyAsk = askFor('history');
export const searchAsk = askFor('search');
export const questionsAsk = askFor('questions');
