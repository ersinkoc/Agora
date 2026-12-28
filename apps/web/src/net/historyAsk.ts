// t-11614 slice 2 (M6): where the chat bar is not drawn (the phone), History opens from the agent's ⋯ menu: the menu asks for the agent,
// and the dialog drawn for that agent's conversation, with no button of its own, opens. One ask at a time, as the last reply's. The search
// in the conversation (t-16198) is asked for in the same way.
let asking: { view: 'history' | 'search'; id: string } | undefined;
const listeners = new Set<() => void>();
const change = (to: typeof asking) => { asking = to; listeners.forEach((l) => l()); };
const askFor = (view: 'history' | 'search') => ({
  ask(id: string) { change({ view, id }); },
  done() { if (asking?.view === view) change(undefined); },
  get: () => (asking?.view === view ? asking.id : undefined),
  subscribe: (l: () => void) => { listeners.add(l); return () => { listeners.delete(l); }; },
});
export const historyAsk = askFor('history');
export const searchAsk = askFor('search');
