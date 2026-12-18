// ADR-0155 Amendment B (t-10723): the notices Needs you lists for gives the leader made that wait for the owner's OK to type, with the
// names the view has. A notice goes when it is dismissed, when its machine lists a live grant that covers the agent (read as the typing
// chip reads them, `GrantReads`), after an hour, or when the window reloads.
import { useEffect, useMemo, useState, useSyncExternalStore } from 'react';
import type { AgentTileModel } from '../model';
import type { BoardModel } from '../net/view';
import { dismissedGiveRefusals, giveNotices, giveRefusalKey, subscribeGiveRefusals, type GiveRefusals } from '../net/giveRefused';
import { onGrantsChanged, sameProject, typingGrantFor, type GrantReads, type ListedGrant } from '../terminal/typingGrant';
import type { GiveNoticeModel } from './GiveRefusedCard';

const TICK_MS = 60_000;

/** `view` is the live view the map belongs to: it is a new object on every update while the map is changed in place. */
export function useGiveNotices(o: { view: unknown; refusals: GiveRefusals | undefined; agents: readonly AgentTileModel[]; boards: readonly BoardModel[];
  machineName: (node: string) => string; grantReads?: GrantReads }): GiveNoticeModel[] {
  const { view, refusals, agents, boards, machineName, grantReads } = o;
  const dismissed = useSyncExternalStore(subscribeGiveRefusals, dismissedGiveRefusals, dismissedGiveRefusals);
  const [now, setNow] = useState(() => Date.now());
  const [listed, setListed] = useState<ReadonlyMap<string, readonly ListedGrant[]>>(() => new Map());
  const size = refusals?.size ?? 0;
  // The machines with a notice to check, as one key (the view's map is changed in place).
  const nodes = [...new Set([...(refusals?.values() ?? [])].filter((r) => r.atMs > (dismissed.get(giveRefusalKey(r)) ?? -Infinity)).map((r) => r.node))].sort().join('\n');

  // The clock only runs while there is something an hour could take away.
  useEffect(() => {
    setNow(Date.now());
    if (size === 0) return;
    const id = window.setInterval(() => setNow(Date.now()), TICK_MS);
    return () => window.clearInterval(id);
  }, [size, nodes]);

  // Each machine's grants, read again when they change (a grant this window signed, ended, or a machine that came back).
  useEffect(() => {
    if (!grantReads || !nodes) return;
    let live = true;
    const read = (m: string) => grantReads.list(m).then((g) => { if (live) setListed((cur) => new Map(cur).set(m, g)); }, () => undefined);
    const offs = nodes.split('\n').map((m) => { void read(m); return onGrantsChanged(m, () => void read(m)); });
    return () => { live = false; offs.forEach((off) => off()); };
  }, [grantReads, nodes]);

  return useMemo(() => {
    const byId = new Map(agents.map((a) => [a.id, a]));
    return giveNotices(refusals, {
      now, dismissed,
      known: (id) => byId.has(id),
      covered: (r) => !!typingGrantFor(listed.get(r.node) ?? [], `agent:${r.agentId}`, r.projectId, now),
    }).map((r) => {
      const task = boards.find((b) => b.shared && sameProject(b.projectId, r.projectId))?.tasks.find((x) => (x.taskId ?? x.id) === r.taskId);
      return { key: giveRefusalKey(r), refusal: r, agent: byId.get(`${r.node}/${r.agentId}`)?.name ?? r.agentId, machine: machineName(r.node), task: task?.title };
    });
    // `view` stands for its map, which is changed in place.
  }, [view, refusals, agents, boards, machineName, listed, now, dismissed]); // eslint-disable-line react-hooks/exhaustive-deps
}
