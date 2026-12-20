// t-11614 slice 2 (M6): where the chat bar is not drawn (the phone), History opens from the agent's ⋯ menu: the menu asks for the agent,
// and the dialog drawn for that agent's conversation, with no button of its own, opens. One ask at a time, as the last reply's.
let asking: string | undefined;
const listeners = new Set<() => void>();
export const historyAsk = {
  ask(id: string) { asking = id; listeners.forEach((l) => l()); },
  done() { if (asking !== undefined) { asking = undefined; listeners.forEach((l) => l()); } },
  get: () => asking,
  subscribe: (l: () => void) => { listeners.add(l); return () => { listeners.delete(l); }; },
};
