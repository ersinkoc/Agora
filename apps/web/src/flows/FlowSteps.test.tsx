// @vitest-environment jsdom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { describe, expect, it } from 'vitest';
import { FlowSteps } from './FlowSteps';
import { FlowEditor } from './FlowEditor';
import { writeFlow } from './flowWrite';
import { LEAD_DEV_REVIEW, LEAD_DEV_REVIEW_BINDINGS } from './flowDemo';

describe('FlowSteps (t-6005)', () => {
  it.each(['steps', 'editor'] as const)('shows each branch limit and exhausted way on its own arm in %s', (view) => {
    for (const both of [false, true]) {
      const flow = structuredClone(LEAD_DEV_REVIEW);
      flow.steps[4] = { id: 'tests-passed', kind: 'branch', ifTrue: { to: 1, max: 2, exhausted: { to: 5 } },
        ifFalse: both ? { to: 2, max: 7, exhausted: { to: 8 } } : { to: 5 } };
      const host = document.createElement('div'), root = createRoot(host);
      act(() => root.render(view === 'steps' ? <FlowSteps flow={flow} /> : <FlowEditor flow={flow} text={writeFlow(flow)} onChange={() => {}} />));
      const arms = host.querySelectorAll('[data-flow-step="tests-passed"] .flow-step__arm');
      expect(arms[0]!.textContent).toContain('at most 2 times, then go on to 6');
      expect(arms[0]!.textContent).not.toContain('7 times');
      if (both) expect(arms[1]!.textContent).toContain('at most 7 times, then go on to 9');
      else expect(arms[1]!.textContent).not.toContain('at most');
      expect(arms[1]!.textContent).not.toContain('2 times');
      act(() => root.unmount());
    }
  });

  it('closes on the actual take and keeps the last step’s other route visible', () => {
    const host = document.createElement('div'), root = createRoot(host);
    const flow = structuredClone(LEAD_DEV_REVIEW);
    flow.steps[5] = { id: 'more', kind: 'take', column: 'todo', next: { to: 6 } };
    const last = flow.steps.at(-1)!;
    if (last.kind !== 'message') throw new Error('message');
    last.next.to = 5;
    act(() => root.render(<FlowSteps flow={flow} />));
    expect(host.textContent).toContain('Then the next task, from 6');
    last.next.to = 1;
    act(() => root.render(<FlowSteps flow={flow} />));
    expect(host.textContent).toContain('then back to 2');
    act(() => root.unmount());
  });

  it('draws every step numbered, the branch’s arms, how many tasks are at a step and the loop back to the start', () => {
    const host = document.createElement('div');
    act(() => createRoot(host).render(<FlowSteps flow={LEAD_DEV_REVIEW} bindings={LEAD_DEV_REVIEW_BINDINGS} here={new Map([['tests', 2]])} />));
    const rows = [...host.querySelectorAll('[data-flow-step]')];
    expect(rows.map((r) => r.getAttribute('data-flow-step'))).toEqual(LEAD_DEV_REVIEW.steps.map((s) => s.id));
    expect(rows[3]!.textContent).toContain('cargo test');
    expect(rows[3]!.textContent).toContain('2 here');
    expect(rows[4]!.textContent).toContain('Passedgo on to 6');
    expect(rows[4]!.textContent).toContain('Failedback to 2');
    expect(host.textContent).toContain('Then the next task, from 1');
    expect(host.textContent).not.toContain('developer');
  });
});
