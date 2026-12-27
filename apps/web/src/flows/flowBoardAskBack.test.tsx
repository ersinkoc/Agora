// @vitest-environment jsdom
// The return total includes Ask edges, but is not an individual edge's budget.
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, expect, it } from 'vitest';
import type { BoardModel } from '../net/view';
import { TaskFlowSection } from './FlowBoard';
import { demoFlowRuns, fixedFlowSource, LEAD_DEV_REVIEW } from './flowDemo';
import { FlowContext } from './flowSource';

const AT = new Date(2026, 11, 11, 14, 0).getTime();
let host: HTMLDivElement;
afterEach(() => { host?.remove(); document.body.innerHTML = ''; });

it('shows total returns without presenting an Ask edge cap as its usage', () => {
  const steps = LEAD_DEV_REVIEW.steps.map((s) => s.id === 'tests-passed' && s.kind === 'branch' ? { ...s, ifFalse: { to: 5 } }
    : s.id === 'review' && s.kind === 'ask' ? { ...s, returned: { to: 1, max: 5 } } : s);
  const flow = { ...LEAD_DEV_REVIEW, steps };
  const run = demoFlowRuns().get(1)!;
  const board: BoardModel = { projectId: 'p', project: 'login-fix', folders: [], leases: [], tasks: [
    { id: 'p/t1', taskId: 't1', title: 'Keep the cookie', status: 'claimed', owner: 'claude · amber', flowRun: run },
  ] };
  host = document.createElement('div'); document.body.append(host);
  act(() => createRoot(host).render(<FlowContext.Provider value={fixedFlowSource('p', AT, { flow })}><TaskFlowSection flowKey="p" task={board.tasks[0]!} /></FlowContext.Provider>));
  expect(host.textContent).toContain('Went back 2 times');
  expect(host.textContent).not.toContain('2 of 5 times');
});
