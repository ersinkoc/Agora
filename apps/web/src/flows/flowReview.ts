import { t } from '../i18n';
import { pauseExplanation, stepSentence, type TaskFlowRun } from './flow';
import { flowOfRun, useProjectFlow, type ProjectFlow } from './flowSource';

/** A pending report may precede the flow's own review request. Tell the person what is known without restricting their decision. */
export function useFlowReview(key: string | undefined, run: TaskFlowRun | undefined): string | undefined {
  const { flow, flows } = useProjectFlow(key);
  return flowReviewNotice(run ? flowOfRun(flows, flow, run) : undefined, run);
}

/** Whether the run stands at the person's decision on the report. */
export function flowAwaitsPerson(current: ProjectFlow | undefined, run: TaskFlowRun): boolean {
  const step = current?.flow?.steps.find((s) => s.id === run.stepId);
  return run.state === 'waiting' && ((step?.kind === 'ask' && step.on === 'review') || (step?.kind === 'wait' && step.on === 'review_decided'));
}

export function flowReviewNotice(current: ProjectFlow | undefined, run: TaskFlowRun | undefined): string | undefined {
  if (!run || run.state === 'ended') return undefined;
  const steps = current?.flow;
  const index = steps?.steps.findIndex((s) => s.id === run.stepId) ?? -1;
  const step = steps?.steps[index];
  if (flowAwaitsPerson(current, run)) return t('flow-review-ready');
  const words: string[] = [];
  if (run.state === 'paused') {
    // The full stop explanation below already names the stop.
    if (run.pausedWhy !== 'stopped') words.push(t('flow-run-paused') + '.');
  } else if (step) words.push(t('flow-review-not-ready'));
  if (steps && step) {
    const sentence = stepSentence(steps, index, current?.bindings);
    words.push(t('flow-review-step', { n: index + 1, step: [sentence.text, sentence.code].filter(Boolean).join(' ') }));
  } else words.push(t('flow-review-unknown'));
  const why = pauseExplanation(run);
  if (why) words.push(why);
  words.push(t('flow-review-early'));
  return words.join(' ');
}
