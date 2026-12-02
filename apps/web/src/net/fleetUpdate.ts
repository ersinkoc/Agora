// ADR-0019 Amendment A decision 8 (t-645 step 3): the whole fleet, one machine at a time. Each machine gets its own signed decision,
// signed only when its turn comes (a decision names one node and lives 5 minutes); the next machine is asked only after the previous one
// is back on the new version with no refusal or put-back said for this send; the first failure or put-back stops the rest, also a
// put-back a machine counted done says later (its new program did not stay up). The hub's own machine goes last.
// This file is the plain part: what a step is, whether a machine still fits its offer, and what the live machine says about a step.
import { compareVersions, updatable, versionShape, type UpdateOffer } from './nodeUpdate';
import type { MachineModel } from './view';

export type FleetStepState = 'waiting' | 'sending' | 'updating' | 'done' | 'skipped' | 'failed' | 'not_sent';

/** One machine of a fleet update: frozen when the dialog opens (the machine as it was, its offer). */
export interface FleetStep {
  machine: MachineModel;
  offer: UpdateOffer;
  state: FleetStepState;
  /** The machine's last word on an update before this send (`NodeUpdateProgress.atMs`): only later words are this send's. */
  since?: number;
  /** The stage the machine last reported for this send. */
  stage?: string;
  /** Why it failed: a refusal code, `put_back`, or `stale` (the machine no longer fits its offer when its turn came). */
  code?: string;
}

/** Whether the live machine still fits an offer: online, taking updates, and on a version older than the offer. */
export function fits(live: MachineModel | undefined, offer: UpdateOffer): boolean {
  return !!live && updatable(live) && compareVersions(live.build ?? '', offer.version) < 0;
}

/** Whether the live machine already runs the offer's version or a newer one (nothing to do there). */
export function alreadyThere(live: MachineModel | undefined, offer: UpdateOffer): boolean {
  return !!live?.build && /^\d/.test(live.build) && compareVersions(live.build, offer.version) >= 0;
}

/** The steps in the order they run: as listed, with the hub's own machine last. */
export function fleetOrder<T extends { machine: MachineModel }>(entries: readonly T[], hubMachine?: string): T[] {
  return [...entries.filter((e) => e.machine.id !== hubMachine), ...entries.filter((e) => e.machine.id === hubMachine)];
}

/** What the live machine says about an `updating` step: still updating (with its stage), done, or failed. */
export function follow(step: FleetStep, live: MachineModel | undefined): FleetStep {
  if (step.state !== 'updating' || !live) return step;
  const word = live.update && live.update.version === step.offer.version && live.update.atMs > (step.since ?? 0) ? live.update : undefined;
  if (word?.stage === 'refused') return { ...step, state: 'failed', stage: word.stage, code: word.code || 'update.failed' };
  if (word?.stage === 'put_back') return { ...step, state: 'failed', stage: word.stage, code: 'put_back' };
  // Done once the machine is back, online, on the new version, with no refusal or put-back said for this send. A done word is not
  // needed: an older program never says it, and a window that connected again has lost the machine's words (the snapshot keeps none).
  if (live.online && live.build === step.offer.version) return { ...step, state: 'done', stage: 'done' };
  return word && word.stage !== step.stage ? { ...step, stage: word.stage } : step;
}

/** Whether a machine already counted done went back: it said its update was put back after this send (the new program did not stay
 *  up), or it runs another version again. A machine that is only away is not. */
export function wentBack(step: FleetStep, live: MachineModel | undefined): boolean {
  if (step.state !== 'done' || !live) return false;
  const word = live.update && live.update.version === step.offer.version && live.update.atMs > (step.since ?? 0) ? live.update : undefined;
  return word?.stage === 'put_back' || (live.online && versionShape(live.build ?? '') && compareVersions(live.build ?? '', step.offer.version) < 0);
}

/** When the run stops at the step `at` (a failure, or the person stopped it), the ones after it that waited are never sent. */
export function stopAfter(steps: readonly FleetStep[], at: number): FleetStep[] {
  return steps.map((s, i) => (i > at && s.state === 'waiting' ? { ...s, state: 'not_sent' } : s));
}
