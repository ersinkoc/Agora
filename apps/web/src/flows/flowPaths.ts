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

/** The first give a run reaches after the person's Accept, before its next Take: accepted work is done, so no board can give it. The writer
 *  refuses such a flow at enable (`agora_core::flow_run::give_after_accept`); the window names the step before signing. */
export function giveAfterAccept(flow: Flow): number | undefined {
  const seen = new Set<number>();
  const pending = flow.steps.flatMap((step) => (step.kind === 'ask' && step.on === 'review' ? targets([step.next]) : []));
  for (const index of pending) {
    const step = flow.steps[index];
    if (!step || seen.has(index) || step.kind === 'take') continue;
    seen.add(index);
    if (step.kind === 'ask') continue;
    pending.push(...targets(step.kind === 'branch' ? [step.ifTrue, step.ifFalse]
      : step.kind === 'wait' ? [step.next, step.givenBack, step.timeout] : [step.next]));
  }
  const gives = [...seen].filter((index) => flow.steps[index]?.kind === 'give');
  return gives.length ? Math.min(...gives) : undefined;
}

/** The first move a run reaches after a give with nothing waited for in between: it takes the card from the agent that was just given it.
 *  The writer refuses such a flow at enable (`agora_core::flow_run::move_after_give`); the window names the step before signing. */
export function moveAfterGive(flow: Flow): number | undefined {
  const seen = new Set<number>();
  const pending = flow.steps.flatMap((step) => (step.kind === 'give' ? targets([step.next]) : []));
  for (const index of pending) {
    const step = flow.steps[index];
    if (!step || seen.has(index)) continue;
    seen.add(index);
    if (step.kind === 'message') pending.push(...targets([step.next]));
  }
  const moves = [...seen].filter((index) => flow.steps[index]?.kind === 'move');
  return moves.length ? Math.min(...moves) : undefined;
}

const targets = (edges: (FlowEdge | undefined)[]): number[] =>
  edges.flatMap((edge) => (edge ? [edge.to, ...(edge.exhausted ? [edge.exhausted.to] : [])] : []));
