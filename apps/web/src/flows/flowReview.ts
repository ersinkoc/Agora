import { t } from '../i18n';
import { reviewReturnRoute } from './flowRead';
import { loopPhrase, pauseExplanation, stepSentence, type TaskFlowRun } from './flow';
import { flowOfRun, useProjectFlow, type ProjectFlow } from './flowSource';

/** A pending report may precede the flow's own review request. Tell the person what is known without restricting their decision. */
export function useFlowReview(key: string | undefined, run: TaskFlowRun | undefined, byPerson: boolean, deciding: boolean) {
  const { flow, flows } = useProjectFlow(key);
  const current = run && flowOfRun(flows, flow, run);
  const notice = flowReviewNotice(current, run, byPerson);
  if (!deciding || !current?.flow || !run || run.state === 'ended') return { notice };
  const route = reviewReturnRoute(current.flow, run.stepId);
  if (!route) return { notice };
  const { index, edge } = route;
  const next = stepSentence(current.flow, edge.to, current.bindings);
  const then = t('board-task-return-step', { step: [next.text, next.code].filter(Boolean).join(' '), n: edge.to + 1 });
  const loop = loopPhrase(current.flow, index, edge);
  return { notice, onReturn: [t('flow-review-return-route', { then }), loop].filter(Boolean).join(' ') };
}

/** Whether the run stands at the person's decision on the report. */
export function flowAwaitsPerson(current: ProjectFlow | undefined, run: TaskFlowRun): boolean {
  const step = current?.flow?.steps.find((s) => s.id === run.stepId);
  return run.state === 'waiting' && ((step?.kind === 'ask' && step.on === 'review') || (step?.kind === 'wait' && step.on === 'review_decided'));
}

export function flowReviewNotice(current: ProjectFlow | undefined, run: TaskFlowRun | undefined, byPerson = false): string | undefined {
  if (!run || run.state === 'ended') return undefined;
  const steps = current?.flow;
  const index = steps?.steps.findIndex((s) => s.id === run.stepId) ?? -1;
  const step = steps?.steps[index];
  if (flowAwaitsPerson(current, run)) return t('flow-review-ready');
  if (byPerson) return t('flow-word-sent_to_review');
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
