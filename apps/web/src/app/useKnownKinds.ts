import { createContext, useEffect, useRef, useState } from 'react';
import { readKnown, writeKnown, type KnownKinds } from '../net/agentKinds';
import type { Live } from '../net/live';
import type { KindChoice } from '../components/StartAgent';

export const MachineKinds = createContext<ReadonlyMap<string, KnownKinds>>(new Map());

// ADR-0094 and ADR-0123: each machine's kinds (their names and providers), as it last reported them, kept in this browser; asked once
// per machine while this window is connected, so an agent's provider is known without opening Settings first.
// `onlineNodes`: the online machines' ids, one per line (a string, so a new view with the same machines asks nothing).
export function useKnownKinds(api: Live | undefined, viewed: boolean, onlineNodes: string, loadKinds: (node: string) => Promise<KindChoice[]>): Map<string, KnownKinds> {
  const [knownKinds, setKnownKinds] = useState<Map<string, KnownKinds>>(() => { try { return readKnown(window.localStorage); } catch { return new Map(); } });
  const askedKinds = useRef(new Set<string>());
  useEffect(() => {
    if (!api || !viewed) { askedKinds.current.clear(); return; }
    let stop = false;
    // Asked by this run and not answered yet: a re-run (another machine came or went) drops this run's answers, so these are asked again.
    const pending = new Set<string>();
    for (const node of onlineNodes.split('\n').filter(Boolean)) {
      if (askedKinds.current.has(node)) continue;
      askedKinds.current.add(node);
      pending.add(node);
      loadKinds(node).then((list) => {
        pending.delete(node);
        if (stop) return;
        setKnownKinds((prev) => {
          const next = new Map(prev);
          next.set(node, { atMs: Date.now(), kinds: list.map((k) => ({ kind: k.kind, name: k.name, installed: k.installed, level: k.level ?? 0, program: k.program ?? '', foundOutside: k.foundOutside, settings: k.settings ?? [], options: k.options ?? [], provider: k.provider ?? '', lastReply: !!k.lastReply, transcript: !!k.transcript })) });
          try { writeKnown(window.localStorage, next); } catch { /* not kept: right for this visit */ }
          return next;
        });
      }, () => { pending.delete(node); if (!stop) askedKinds.current.delete(node); }); // asked again when the machine comes back
    }
    return () => { stop = true; for (const node of pending) askedKinds.current.delete(node); };
  }, [api, viewed, onlineNodes, loadKinds]);
  return knownKinds;
}
