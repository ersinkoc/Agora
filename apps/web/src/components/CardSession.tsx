import { createContext, useContext, useState } from 'react';
import { t } from '../i18n';
import type { AgentTileModel } from '../model';
import type { SessionRow } from '../net/sessions';
import type { MachineModel } from '../net/view';

type Loader = (node: string, path: string, kind: string, account: string) => Promise<SessionRow[]>;
export const CardSessionSource = createContext<Loader | undefined>(undefined);

export function heldTitle(rows: SessionRow[], localId: string) {
  const matches = rows.filter(row => row.agentId === localId && row.state === 'running');
  return matches.length === 1 ? matches[0]?.title : undefined;
}

// Only an explicit menu action asks for titles. Never put conversation content in saved designs.
export function useCardSessions() {
  const load = useContext(CardSessionSource);
  const [results, setResults] = useState(new Map<string, { source: Loader; run: string; request: symbol; title?: string; notice?: string }>());
  return (a: AgentTileModel, machine?: MachineModel) => {
    const node = a.machineId, path = a.worktree?.path, kind = a.kind;
    if (!load || !node || !path || !kind || !a.runId?.length || a.closed || a.hostKind ||
      !a.id.startsWith(node + '/') || !machine?.online || kind === 'shell') return;
    // The hub checks agent.sessions.v1 on the command. That capability is not in the window’s published subset.
    const run = a.runId.join('.');
    const result = results.get(a.id);
    const value = result?.run === run && result.source === load ? result : undefined;
    return {
      title: value?.title, notice: value?.notice,
      action: { label: t('cards-load-title'), icon: 'history' as const, run: async () => {
        const request = Symbol();
        setResults(prev => new Map(prev).set(a.id, { source: load, run, request, notice: t('start-session-loading') }));
        const set = (title?: string, notice?: string) => setResults(prev =>
          prev.get(a.id)?.request === request ? new Map(prev).set(a.id, { source: load, run, request, title, notice }) : prev);
        try {
          const title = heldTitle(await load(node, path, kind, a.account ?? ''), a.id.slice(node.length + 1));
          set(title, title ? undefined : t('cards-missing-title'));
        } catch { set(undefined, t('cards-title-error')); }
      } },
    };
  };
}
