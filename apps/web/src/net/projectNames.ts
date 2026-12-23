import type { AgentTileModel } from '../model';
import { foldProjectSpelling } from './projectSpelling';

// t-4476, F519161: Projects and Team chat name one project alike across differently named checkouts.
// Count closed agents too so stopping an agent cannot change the name. Break ties in code-unit order.
export function projectNames(
  fleet: Iterable<Pick<AgentTileModel, 'projectId' | 'project'>>,
  keyOf: (id: string) => string = foldProjectSpelling,
): Map<string, string> {
  const counts = new Map<string, Map<string, number>>();
  for (const a of fleet) {
    if (!a.projectId || !a.project) continue;
    const key = keyOf(a.projectId);
    const c = counts.get(key) ?? new Map<string, number>();
    c.set(a.project, (c.get(a.project) ?? 0) + 1);
    counts.set(key, c);
  }
  const names = new Map<string, string>();
  for (const [key, c] of counts) {
    let best: [string, number] | undefined;
    for (const [name, n] of c) if (!best || n > best[1] || (n === best[1] && name < best[0])) best = [name, n];
    if (best) names.set(key, best[0]);
  }
  return names;
}
