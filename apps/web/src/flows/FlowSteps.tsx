// t-6005 (ADR-0169 decision 7): a flow's steps as numbered sentences, each with its kind's icon, as Set up a flow and the Flow page draw
// them (docs/ux/flows.md). A branch shows its two arms; a back edge its limit; "n here" counts the tasks at a step.
import { Icon, type IconName } from '../components/Icon';
import { t } from '../i18n';
import { stepSentence, type Flow, type FlowBinding, type FlowStepKind } from './flow';
import './flows.css';

export const STEP_ICON: Record<FlowStepKind, IconName> = {
  take: 'take', give: 'move', wait: 'clock', check: 'terminal', branch: 'split', move: 'board', message: 'chat', ask: 'person',
};

export function FlowSteps({ flow, bindings, here, action }: {
  flow: Flow;
  bindings?: readonly FlowBinding[];
  /** How many tasks are at each step, by step id. */
  here?: ReadonlyMap<string, number>;
  /** Something to put at the end of a step's row (Set up's Change on a check). */
  action?: (index: number) => React.ReactNode;
}) {
  // An edge to any Take starts the next task there.
  const last = flow.steps.at(-1);
  const nextTake = last && 'next' in last && flow.steps[last.next.to]?.kind === 'take' ? last.next.to + 1 : undefined;
  return (
    <ol className="flow-steps" data-flow-steps="">
      {flow.steps.map((step, i) => {
        const s = stepSentence(flow, i, bindings);
        const count = here?.get(step.id) ?? 0;
        const end = action?.(i) ?? (count > 0 ? <span className="flow-step__here">{t('flow-steps-here', { count })}</span> : null);
        return (
          <li key={step.id} className="flow-step" data-flow-step={step.id}>
            <span className="flow-step__n">{i + 1}</span>
            <span className={`flow-step__kind flow-step__kind--${step.kind}`}><Icon name={STEP_ICON[step.kind]} className="size-3.5" /></span>
            <span className="flow-step__text" dir="auto">
              {s.text}{s.code !== undefined && <> <code className="flow-step__code">{s.code}</code></>}
              {s.sub && <span className="flow-step__sub">{s.sub}</span>}
              {s.arms && (
                <span className="flow-step__arms">
                  <span className="flow-step__arm"><b className="flow-step__arm-word flow-step__arm-word--passed">{t('flow-arm-passed')}</b><span>{s.arms.passed}{s.arms.passedLoop && <span className="text-muted"> · {s.arms.passedLoop}</span>}</span></span>
                  <span className="flow-step__arm"><b className="flow-step__arm-word flow-step__arm-word--failed">{t('flow-arm-failed')}</b><span>{s.arms.failed}{s.arms.failedLoop && <span className="text-muted"> · {s.arms.failedLoop}</span>}</span></span>
                </span>
              )}
              {s.then && (!nextTake || i !== flow.steps.length - 1) && <span className="flow-step__sub">{s.then}</span>}
            </span>
            {end ? <span className="flow-step__end">{end}</span> : <span />}
          </li>
        );
      })}
      {nextTake && (
        <li className="flow-step flow-step--again">
          <span className="flow-step__n" />
          <span className="flow-step__kind"><Icon name="wentBack" className="size-3.5" /></span>
          <span className="flow-step__text text-muted">{t('flow-steps-again', { n: nextTake })}</span>
          <span />
        </li>
      )}
    </ol>
  );
}
