// For tests only (net/tellOnce.test.ts, AttentionLayer and AgentAlerts tests): the windows of one browser share one lock manager.
import type { Locks } from './tellOnce';

/** A lock manager as the browser keeps one per origin: shared locks beside each other, an exclusive one alone, waiting requests in turn. */
export function fakeLocks(): Locks & { heldNames(): string[] } {
  type Hold = { name: string; mode: 'shared' | 'exclusive' };
  const held: Hold[] = [];
  const waiting: { hold: Hold; grant: () => void }[] = [];
  const free = (h: Hold) => (h.mode === 'exclusive' ? !held.some((x) => x.name === h.name) : !held.some((x) => x.name === h.name && x.mode === 'exclusive'));
  const pump = () => {
    const blocked = new Set<string>();
    for (let i = 0; i < waiting.length; i++) {
      const w = waiting[i]!;
      if (blocked.has(w.hold.name)) continue;
      if (free(w.hold)) { waiting.splice(i, 1); i--; w.grant(); } else blocked.add(w.hold.name);
    }
  };
  return {
    request(name, { mode }, callback) {
      const hold = { name, mode };
      return new Promise((resolve, reject) => {
        const grant = () => {
          held.push(hold);
          let out: Promise<unknown>;
          try { out = callback(); } catch (e) { out = Promise.reject(e); }
          void out.then(resolve, reject).finally(() => { held.splice(held.indexOf(hold), 1); pump(); });
        };
        // Requests queue per name, as the browser's do.
        if (free(hold) && !waiting.some((w) => w.hold.name === name)) grant(); else waiting.push({ hold, grant });
      });
    },
    query: async () => ({ held: held.map((h) => ({ name: h.name, mode: h.mode })) }),
    heldNames: () => held.map((h) => h.name),
  };
}
