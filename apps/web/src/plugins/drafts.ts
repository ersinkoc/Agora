// Prepared prompts (ADR-0114 Amendment B, B5): where a plugin's text waits for a chat agent's message box, in this window only (never on
// the hub, never signed). Every message box on screen registers while it is drawn and says what it holds, so the person's draft is never
// touched: a box that holds text, or text still waiting for a box, answers `busy`. A prepared text waits only briefly: the action brings
// the agent's pane forward at once, and a box drawn much later does not take text the person no longer expects.

export interface PreparedDraft {
  readonly agent: string;
  readonly text: string;
  /** The plugin's name (plain text, checked with its manifest) and whether it was loaded for development, for the box's line. */
  readonly plugin: { readonly name: string; readonly dev: boolean };
  readonly at: number;
}

/** How long a prepared text waits for its agent's box. */
export const DRAFT_WAIT_MS = 5000;

export function draftStore(clock: () => number = () => Date.now()) {
  const boxes = new Map<object, { agent: string; text: () => string }>();
  const waiting = new Map<string, PreparedDraft>();
  const listeners = new Set<() => void>();
  const fresh = (d: PreparedDraft | undefined) => !!d && clock() - d.at <= DRAFT_WAIT_MS;
  return {
    /** A message box of `agent` drawn now; `text` reads what it holds. Returns the function that takes it away. */
    register(agent: string, text: () => string): () => void {
      const key = {};
      boxes.set(key, { agent, text });
      return () => { boxes.delete(key); };
    },
    /** Whether `agent` has a box that holds text now (the person's or a plugin's), or a prepared text still waiting for a box. */
    holdsText(agent: string): boolean {
      if (fresh(waiting.get(agent))) return true;
      for (const b of boxes.values()) if (b.agent === agent && b.text().trim() !== '') return true;
      return false;
    },
    /** A plugin's text for `agent`'s box (the caller checked it is free). */
    put(agent: string, text: string, plugin: PreparedDraft['plugin']): void {
      waiting.set(agent, Object.freeze({ agent, text, plugin: Object.freeze({ ...plugin }), at: clock() }));
      for (const f of [...listeners]) f();
    },
    /** The text waiting for `agent`'s box, taken once; nothing once it waited too long. */
    take(agent: string): PreparedDraft | undefined {
      const d = waiting.get(agent);
      waiting.delete(agent);
      return fresh(d) ? d : undefined;
    },
    subscribe(f: () => void): () => void {
      listeners.add(f);
      return () => { listeners.delete(f); };
    },
  };
}
export type DraftStore = ReturnType<typeof draftStore>;

/** The window's one store. */
export const drafts: DraftStore = draftStore();
