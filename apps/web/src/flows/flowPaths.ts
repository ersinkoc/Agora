import type { Flow, FlowEdge } from './flow';

const cache = new WeakMap<Flow, readonly ReadonlySet<string | undefined>[]>();

/** Possible holders after each step. Each Take begins a fresh card; joins retain every possible holder, including no assignment.
 * Parsed flows are immutable in the window, so all cards of one version share this bounded graph walk. */
export function holdersAt(flow: Flow): readonly ReadonlySet<string | undefined>[] {
  const cached = cache.get(flow);
  if (cached) return cached;
  const seen = flow.steps.map(() => new Set<string | undefined>());
  const pending: { index: number; holder?: string }[] = flow.steps.flatMap((step, index) => step.kind === 'take' ? [{ index }] : []);
  for (const { index, holder } of pending) {
    const step = flow.steps[index];
    if (!step) continue;
    const nextHolder = step.kind === 'give' ? step.slot : holder;
    const visited = seen[index]!;
    if (visited.has(nextHolder)) continue;
    visited.add(nextHolder);
    const edges: (FlowEdge | undefined)[] = step.kind === 'branch' ? [step.ifTrue, step.ifFalse]
      : step.kind === 'wait' ? [step.next, step.givenBack, step.timeout]
      : step.kind === 'ask' ? [step.next, step.returned] : [step.next];
    for (const edge of edges) {
      for (const target of [edge?.to, edge?.exhausted?.to]) {
        if (target !== undefined && flow.steps[target]?.kind !== 'take') pending.push({ index: target, holder: nextHolder });
      }
    }
  }
  cache.set(flow, seen);
  return seen;
}
