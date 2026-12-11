// @vitest-environment jsdom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { describe, expect, it } from 'vitest';
import { FlowSteps } from './FlowSteps';
import { LEAD_DEV_REVIEW, LEAD_DEV_REVIEW_BINDINGS } from './flowDemo';

describe('FlowSteps (t-6005)', () => {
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
