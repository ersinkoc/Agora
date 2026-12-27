import type { Flow } from './flow';
import { holdersAt } from './flowPaths';

/** Each part that can hold the task or its review when a check runs, and the check's one-based step number. */
export function checksByHolder(flow: Flow): Map<string, number[]> {
  const checks = new Map<string, Set<number>>();
  const holders = holdersAt(flow);
  for (const [index, step] of flow.steps.entries()) {
    if (step.kind !== 'check') continue;
    for (const holder of holders[index] ?? []) {
      if (holder === undefined) continue;
      const steps = checks.get(holder) ?? new Set<number>();
      steps.add(index + 1);
      checks.set(holder, steps);
    }
  }
  return new Map([...checks].map(([holder, steps]) => [holder, [...steps].sort((a, b) => a - b)]));
}
