// @vitest-environment jsdom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { BoardEditContext } from '../components/boardContexts';
import { STAGE_TODO } from '../components/boardColumns';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { BoardModel } from '../net/view';
import { BoardFlowLine, FlowCardStep, FlowNoteFold, FlowRunLine, TaskFlowSection, splitNote } from './FlowBoard';
import { BoardReviewContext } from '../components/BoardReview';
import { FlowPage } from './FlowPage';
import { DEMO_FLOW_SHA, demoFlowRuns, fixedFlowSource } from './flowDemo';
import { FlowContext, flowKey, type FlowSource, type ProjectFlow } from './flowSource';
import { FlowEnds } from '../components/FlowEndCard';
import { pauseReason } from './flowPause';
import { setLanguage, t } from '../i18n';
import { blockedByFlow, pauseExplanation, type TaskFlowRun } from './flow';
import { BoardColumns } from '../components/BoardBody';
import { BoardView } from '../components/BoardView';

const AT = new Date(2026, 11, 11, 14, 0).getTime();
const runs = demoFlowRuns();
const board: BoardModel = { projectId: 'p', project: 'login-fix', folders: [], leases: [], tasks: [
  { id: 'p/t1', taskId: 't1', title: 'Keep the cookie', status: 'claimed', owner: 'claude · amber', flowRun: runs.get(1) },
  { id: 'p/t2', taskId: 't2', title: 'Read the auth flow', status: 'claimed', owner: 'claude · sky', flowRun: runs.get(2) },
  { id: 'p/t3', taskId: 't3', title: 'Add a test', status: 'open', owner: '', flowRun: runs.get(3) },
] };
let host: HTMLDivElement;
const mount = (source: FlowSource, node: React.ReactNode) => {
  host = document.createElement('div'); document.body.append(host);
  act(() => createRoot(host).render(<FlowContext.Provider value={source}>{node}</FlowContext.Provider>));
};
afterEach(() => { host?.remove(); document.body.innerHTML = ''; setLanguage('en'); });

describe('a flow on the board (t-6005)', () => {
  it('keeps the person first, reads that report in place and leaves other runs alone', async () => {
    const source = fixedFlowSource('p', AT, { flow: { ...fixedFlowSource('p', AT).flow('p')!.flow!, atOnce: 5 } });
    const read = vi.fn(async () => ({ summary: 'Checks are green' }));
    const decide = vi.fn();
    const active: BoardModel = { ...board, tasks: [
      { ...board.tasks[0]!, flowRun: runs.get(5), status: 'review', review: { state: 'pending', revision: 3 } },
      { ...board.tasks[1]!, flowRun: { ...runs.get(2)!, state: 'paused', pausedWhy: 'timeout' } },
      { ...board.tasks[2]!, flowRun: runs.get(2) },
    ] };
    mount(source, <BoardReviewContext.Provider value={{ read, decide }}><FlowPage phone board={active} /></BoardReviewContext.Provider>);
    const head = host.querySelector('[data-flow-hand]')!;
    expect(head.textContent).toContain('3 tasks in the flow (at most 5 at once)');
    expect([...head.querySelectorAll('[data-used]')].map(x => x.getAttribute('data-used'))).toEqual(['person', 'paused', 'active']);
    expect(host.querySelector('[data-flow-pause-reason]')?.textContent).toContain('may have made changes');
    const button = host.querySelector('.flow-task button .flow-run')!.closest('button')!;
    await act(async () => button.click());
    expect(read).toHaveBeenCalledWith({ projectId: 'p', taskId: 't1', reportRevision: 3 });
    expect(host.textContent).toContain('Checks are green');
    expect(host.textContent).toContain('Accept');
    expect(host.textContent).toContain('Return');
    expect(decide).not.toHaveBeenCalled();
  });

  it('explains a missing label only in To do details and only when no flow can take the card by label', () => {
    const source = fixedFlowSource('p', AT);
    const task = { id: 'p/t1', title: 'Fix login', status: 'open' };
    const f = source.flow('p')!;
    const any = { ...f, sha: 'cd'.repeat(32), flow: { ...f.flow!, steps: f.flow!.steps.map((s) => s.kind === 'take' ? { ...s, label: undefined } : s) } };
    const hint = (flows: ProjectFlow[], labels?: string[]) => {
      mount({ ...source, flows: () => flows }, <TaskFlowSection flowKey="p" task={task} todoLabels={labels} />);
      const result = host.querySelector('[data-flow-missing-label]')?.textContent;
      host.remove();
      return result;
    };
    expect(hint([f], [])).toContain('“flow”');
    expect(hint([f], ['bug'])).toContain('“flow”');
    expect(hint([f], [' FLOW '])).toBeUndefined();
    expect(hint([f])).toBeUndefined();
    expect(hint([f, any], [])).toBeUndefined();
    const other = { ...any, flow: { ...any.flow, steps: any.flow.steps.map((s) => s.kind === 'take' ? { ...s, label: 'docs' } : s) } };
    expect(hint([f, other], [])).toContain('flow, docs');
    expect(hint([f, other], ['docs'])).toBeUndefined();
    expect(hint([{ ...f, state: 'stopped' }], [])).toBeUndefined();
    expect(hint([{ ...f, flow: undefined }], [])).toBeUndefined();
  });

  it('explains an exhausted task budget and the way to continue on its flow-list row', () => {
    const base = fixedFlowSource('p', AT), first = base.flow('p')!;
    const spent = { ...first, name: 'spent', sha: 'cd'.repeat(32), state: 'budget_spent' as const };
    mount({ ...base, flow: () => spent, flows: () => [first, spent] }, <FlowPage board={board} />);
    const line = host.querySelector(`[data-flow-list-row="${spent.sha}"] [data-flow-budget]`);
    expect(line?.textContent).toContain('All permitted tasks were taken.');
    expect(line?.textContent).toContain('Set up again to continue.');
  });

  it('explains an early pending report in the card’s Flow details too', () => {
    const source = fixedFlowSource('p', AT), flow = source.flow('p')!;
    const task = { ...board.tasks[0]!, review: { state: 'pending' }, flowRun: { name: flow.name, sha: flow.sha, stepId: 'tests', loopCount: 0, state: 'running' as const } };
    mount(source, <TaskFlowSection flowKey="p" task={task} />);
    expect(host.querySelector('[data-flow-section] [data-review-flow]')?.textContent).toContain('The flow hasn’t asked for your decision on this report yet.');
  });

  it.each(['en', 'tr'])('says an empty Backlog in words in %s', (language) => {
    setLanguage(language);
    const base = fixedFlowSource('p', AT);
    mount({ ...base, matchingTasks: () => 0, backlogTasks: () => 0 }, <FlowPage board={board} />);
    const text = host.querySelector('[data-flow-no-todo]')?.textContent;
    expect(text).toContain(language === 'en' ? 'None are in the Backlog either.' : 'Bekleyen sütununda da bu etiketi taşıyan uygun kart yok.');
    expect(text).not.toContain('0');
  });

  it('explains an older writer refusing a budget-spent Stop and gives a next step', async () => {
    const stop = vi.fn(async () => { throw 'flow-refused-not-enabled'; });
    mount({ ...fixedFlowSource('p', AT, { state: 'budget_spent' }), stop }, <BoardFlowLine flowKey="p" tasks={[]} onOpen={() => {}} />);
    act(() => host.querySelector<HTMLButtonElement>('[data-flow-stop="flow"]')!.click());
    const confirm = [...document.querySelectorAll('button')].find((b) => b.textContent === 'Stop flow')!;
    await act(async () => confirm.click());
    expect(host.querySelector('[role="alert"]')?.textContent).toContain('The flow was not stopped. If it is still paused at its task limit, update Agora on the machine that keeps this board');
    expect(stop).toHaveBeenCalledTimes(1);
    expect(host.querySelector<HTMLButtonElement>('[data-flow-stop="flow"]')!.disabled).toBe(false);
  });

  // t-15889: a refused stop says what is true, in both languages, and the general sentence only for a failure nobody can name.
  it.each([
    ['en', 'flow-refused-task-ended', 'The flow is no longer running on this task.'],
    ['tr', 'flow-refused-task-ended', 'Akış artık bu görevde çalışmıyor.'],
    ['en', 'flow-refused-not-enabled', 'This flow is not running any more.'],
    ['en', 'flow-refused-forbidden', 'Only the owner sets up or stops a flow.'],
    ['en', 'flow-setup-failed', 'The flow was not stopped. Try again.'],
  ])('says in %s why a card’s stop was refused: %s', async (language, refusal, words) => {
    setLanguage(language);
    const base = fixedFlowSource('p', AT), flow = base.flow('p')!;
    const stop = vi.fn(async () => { throw refusal; });
    const task = { ...board.tasks[0]!, flowRun: { name: flow.name, sha: flow.sha, stepId: 'tests', loopCount: 0, state: 'running' as const } };
    mount({ ...base, stop }, <TaskFlowSection flowKey="p" task={task} />);
    act(() => host.querySelector<HTMLButtonElement>('[data-flow-stop="task"]')!.click());
    const confirm = [...document.querySelectorAll<HTMLButtonElement>('[role=dialog] button, [role=alertdialog] button')].find((b) => b.textContent === t('flow-stop-task'))!;
    await act(async () => confirm.click());
    expect(stop).toHaveBeenCalledWith('p', flow.sha, 't1');
    expect(host.querySelector('[role="alert"]')?.textContent).toBe(words);
  });

  it('says why an enabled flow has no labelled card to take and leads to its board', () => {
    const onOpenBoard = vi.fn();
    const base = fixedFlowSource('p', AT);
    mount({ ...base, matchingTasks: () => 0, backlogTasks: () => 3 }, <FlowPage board={board} onOpenBoard={onOpenBoard} />);
    const hint = host.querySelector('[data-flow-no-todo]')!;
    expect(hint?.textContent).toContain('No eligible card labelled “flow” is in To do. Matching cards in the Backlog: 3.');
    act(() => hint.querySelector<HTMLButtonElement>('button')!.click());
    expect(onOpenBoard).toHaveBeenCalledTimes(1);
  });

  it('does not present the total across loops as one incoming edge’s usage', () => {
    const base = fixedFlowSource('p', AT), current = structuredClone(base.flow('p')!);
    current.flow!.steps[4] = { id: 'tests-passed', kind: 'branch', ifTrue: { to: 1, max: 1 }, ifFalse: { to: 2, max: 7 } };
    const run = { ...runs.get(1)!, stepId: 'give-developer', loopCount: 4 };
    mount({ ...base, flow: () => current }, <TaskFlowSection flowKey="p" task={{ ...board.tasks[0]!, flowRun: run }} />);
    expect(host.textContent).toContain('Went back 4 times');
    expect(host.textContent).not.toContain('4 of 1');
    expect(host.textContent).not.toContain('4 of 7');
  });

  it('keeps a budget-spent flow visible and stops its exact version only after confirmation', async () => {
    const stop = vi.fn(async () => {}), dismiss = vi.fn();
    const source = { ...fixedFlowSource('p', AT, { state: 'budget_spent' }), stop, dismiss };
    mount(source, <BoardFlowLine flowKey="p" tasks={[]} onOpen={() => {}} />);
    expect(host.querySelector('[aria-label="Hide this line"]')).toBeNull();
    act(() => host.querySelector<HTMLButtonElement>('[data-flow-stop="flow"]')!.click());
    expect(stop).not.toHaveBeenCalled();
    const confirm = [...document.querySelectorAll('button')].find((b) => b.textContent === 'Stop flow')!;
    await act(async () => confirm.click());
    expect(stop).toHaveBeenCalledTimes(1);
    expect(stop).toHaveBeenCalledWith('p', DEMO_FLOW_SHA, undefined);
    expect(dismiss).not.toHaveBeenCalled();
  });

  it('shows the single flow in force even when an old dismissal hides the last flow', () => {
    const base = fixedFlowSource('p', AT, { state: 'budget_spent' });
    mount({ ...base, flow: () => undefined, flows: () => [base.flow('p')!] }, <FlowPage board={board} />);
    expect(host.querySelector('[data-flow-page="none"]')).toBeNull();
    expect(host.querySelector('[data-flow-stop="flow"]')).not.toBeNull();
  });

  it('shows the flow line with what of its limits is used, and Stop asks before it stops', async () => {
    const stop = vi.fn(async () => {});
    mount({ ...fixedFlowSource('p', AT), stop }, <BoardFlowLine flowKey="p" tasks={board.tasks} onOpen={() => {}} />);
    const line = host.querySelector('[data-flow-line]')!;
    expect(line.getAttribute('data-flow-line')).toBe('enabled');
    expect(line.textContent).toContain('Flow lead-dev-review');
    expect(line.textContent).toContain('3 of 10 tasks taken · up to 20 checks an hour · until');
    act(() => host.querySelector<HTMLButtonElement>('[data-flow-stop="flow"]')!.click());
    expect(stop).not.toHaveBeenCalled();
    expect(document.body.textContent).toContain('Stop the flow lead-dev-review?');
    const confirm = [...document.querySelectorAll('button')].find((b) => b.textContent === 'Stop flow')!;
    await act(async () => confirm.click());
    expect(stop).toHaveBeenCalledWith('p', DEMO_FLOW_SHA, undefined);
  });

  it.each(['en', 'tr'])('says that a machine does not trust the device a running flow was signed on, on the line and the page, in %s (t-17060)', (language) => {
    setLanguage(language);
    try {
      const source = { ...fixedFlowSource('p', AT), untrusted: () => ['Laptop', 'Server'] } as FlowSource;
      mount(source, <><BoardFlowLine flowKey="p" tasks={board.tasks} onOpen={() => {}} /><FlowPage board={board} phone /></>);
      const said = language === 'en' ? 'Laptop and Server don’t trust the device this flow was signed on, so the flow does nothing there.'
        : 'Laptop ve Server bu akışın imzalandığı cihaza güvenmiyor; akış o makinelerde iş yapmaz.';
      expect(host.querySelector('[data-flow-line]')!.textContent).toContain(said);
      expect(host.querySelector('[data-flow-page]')!.textContent).toContain(said);
      expect(host.querySelector('[data-flow-untrusted] a, a[href="#/device"]')).not.toBeNull();
    } finally { setLanguage('en'); }
  });

  it.each(['en', 'tr'])('names the machine that refuses a waiting give on the card and in its details, in %s (t-17060)', (language) => {
    setLanguage(language);
    try {
      const run = { name: 'x', sha: DEMO_FLOW_SHA, stepId: 'give-developer', loopCount: 0, state: 'waiting' as const };
      const untrusted = vi.fn((_: unknown, slot?: string) => (slot === 'developer' ? ['Laptop'] : ['Laptop', 'Server']));
      const source = { ...fixedFlowSource('p', AT), untrusted } as FlowSource;
      const draw = (flowRun: TaskFlowRun) => mount(source, <><FlowRunLine flowKey="p" run={flowRun} /><FlowCardStep flowKey="p" run={flowRun} /><TaskFlowSection flowKey="p" task={{ id: 'a', title: 'a', flowRun }} /></>);
      draw(run);
      const whole = language === 'en' ? 'Laptop doesn’t trust the device this flow was signed on, so the flow does nothing there.' : 'Laptop bu akışın imzalandığı cihaza güvenmiyor; akış orada iş yapmaz.';
      const line = host.querySelector('[data-flow-run]')!;
      expect(line.textContent).toBe(language === 'en' ? 'Laptop doesn’t trust the signing device' : 'Laptop imzalayan cihaza güvenmiyor');
      expect(line.getAttribute('title')).toContain(whole);
      expect([...host.querySelectorAll('[data-flow-run-untrusted]')].map((e) => e.textContent!.startsWith(whole))).toEqual([true, true]);
      // A task that is with its part already, or past it, waits for something else.
      for (const other of [{ ...run, state: 'running' as const }, { ...run, stepId: 'review' }]) {
        draw(other);
        expect(host.querySelector('[data-flow-run-untrusted]')).toBeNull();
        expect(host.querySelector('[data-flow-run]')!.textContent).not.toContain('Laptop');
      }
    } finally { setLanguage('en'); }
  });

  it.each(['en', 'tr'])('says beside a waiting check that its machine is offline, on the card and in its details, in %s (t-17233)', (language) => {
    setLanguage(language);
    try {
      const base = fixedFlowSource('p', AT), flow = base.flow('p')!;
      const check = flow.flow!.steps.find((s) => s.kind === 'check')!.id;
      const run: TaskFlowRun = { name: 'x', sha: DEMO_FLOW_SHA, stepId: check, loopCount: 0, state: 'waiting' };
      const offlineHolder = vi.fn((_: unknown, slot: string, id: string) => (slot === 'developer' && id === 'n/dev' ? 'Laptop' : undefined));
      const draw = (flowRun: TaskFlowRun, ownerId?: string) => mount({ ...base, offlineHolder }, <><FlowRunLine flowKey="p" run={flowRun} ownerId={ownerId} /><TaskFlowSection flowKey="p" task={{ id: 'a', title: 'a', ownerId, flowRun }} /></>);
      draw(run, 'n/dev');
      const said = language === 'en' ? 'Laptop is offline' : 'Laptop çevrimdışı';
      const line = host.querySelector('[data-flow-run]')!;
      expect(line.textContent).toBe(`${language === 'en' ? 'Waiting' : 'Bekliyor'} · ${said}`);
      expect(line.getAttribute('title')).toContain(said);
      expect(host.querySelector('[data-flow-check-offline]')?.textContent).toBe(said);
      // No agent known, another agent, a check that runs, and another step: nothing is said.
      for (const [other, id] of [[run, undefined], [run, 'n/rev'], [{ ...run, state: 'running' as const }, 'n/dev'], [{ ...run, stepId: 'give-developer' }, 'n/dev']] as const) {
        draw(other, id);
        expect(host.textContent).not.toContain(said);
      }
    } finally { setLanguage('en'); }
  });

  it('says that a flow in force stands still at a paused task, why, and how it goes on (t-17060)', () => {
    const source = { ...fixedFlowSource('p', AT), enable: async () => {} } as FlowSource;
    const stopped = { ...board.tasks[0]!, title: 'Fix the bill', flowRun: { name: 'x', sha: DEMO_FLOW_SHA, stepId: 'tests', loopCount: 0, state: 'paused' as const, pausedWhy: 'refused' as const } };
    mount(source, <BoardFlowLine flowKey="p" tasks={[stopped]} onOpen={() => {}} />);
    const line = host.querySelector('[data-flow-line]')!;
    expect(line.textContent).toContain('Paused');
    expect(line.textContent).not.toContain('Running');
    expect(line.textContent).toContain('“Fix the bill”: A step was refused or could not finish.');
    expect(line.textContent).not.toContain('it may have run');
    expect(line.textContent).toContain('Set up again…');
    expect(host.querySelector('[data-flow-stop="flow"]')).not.toBeNull();
    host.remove();
    mount(source, <FlowPage board={{ ...board, tasks: [stopped] }} />);
    expect(host.querySelector('[data-flow-still]')?.textContent).toContain('To go on, set the flow up again.');
    expect(host.querySelector('[data-flow-change]')?.textContent).toContain('Set up again…');
    host.remove();
    // Another task of the same flow goes on: it does run.
    mount(source, <BoardFlowLine flowKey="p" tasks={[stopped, { ...stopped, flowRun: { ...stopped.flowRun, state: 'running' as const } }]} onOpen={() => {}} />);
    expect(host.textContent).toContain('Running');
    expect(host.textContent).not.toContain('Fix the bill');
  });

  it('says a paused flow, and draws nothing with no source or no flow', () => {
    mount(fixedFlowSource('p', AT, { state: 'budget_spent' }), <BoardFlowLine flowKey="p" tasks={[]} onOpen={() => {}} />);
    expect(host.textContent).toContain('It took its 10 tasks.');
    expect(host.querySelector('[data-flow-stop="flow"]')).not.toBeNull();
    host.remove();
    mount(fixedFlowSource('other', AT), <BoardFlowLine flowKey="p" tasks={[]} onOpen={() => {}} />);
    expect(host.textContent).toBe('');
  });

  it('says what it does not know of a flow set up before the window opened: no limits, no end, no parts (S5b)', () => {
    const known = { known: 'runs' as const, flow: undefined, bindings: [], expiresAtMs: 0, issuedAtMs: 0, setBy: undefined };
    mount(fixedFlowSource('p', AT, known), <BoardFlowLine flowKey="p" tasks={board.tasks} onOpen={() => {}} />);
    const line = host.querySelector('[data-flow-line]')!;
    expect(line.textContent).toContain('Flow lead-dev-review');
    expect(line.textContent).toContain('set up before this window opened');
    expect(line.textContent).not.toMatch(/tasks|checks|until/);
    expect(host.querySelector('[data-flow-stop="flow"]')).not.toBeNull();
    host.remove();
    mount(fixedFlowSource('p', AT, known), <FlowPage board={board} />);
    expect(host.querySelector('[data-flow-known="runs"]')?.textContent).toContain('Set up before this window opened.');
    expect(host.querySelector('.flow-uses')).toBeNull();
    expect(host.textContent).toContain('This window does not know who does each part yet.');
    expect(host.textContent).toContain('This window does not know this flow’s steps yet.');
    expect(host.textContent).not.toMatch(/until|Set up by/);
    host.remove();
    mount(fixedFlowSource('p', AT, { ...known, known: 'state', state: 'budget_spent' }), <BoardFlowLine flowKey="p" tasks={[]} onOpen={() => {}} />);
    expect(host.textContent).toContain('It took all its tasks.');
  });

  it('says that the flow set a card aside, without naming a column it is not in, on the card and in its details (t-6005)', () => {
    const fields = { releaseReason: 'blocked', releasedBy: 'flow' };
    const setAside: BoardModel = { ...board, tasks: [
      { id: 'p/t4', taskId: 't4', title: 'Set aside', status: 'open', owner: '', fields },
      { id: 'p/t5', taskId: 't5', title: 'Given back', status: 'open', owner: '', fields: { releaseReason: 'blocked', releasedBy: 'agent-3' } },
    ] };
    expect(blockedByFlow(setAside.tasks[0]!)).toBe(true);
    expect(blockedByFlow({ ...setAside.tasks[0]!, status: 'claimed' })).toBe(false);
    expect(blockedByFlow(setAside.tasks[1]!)).toBe(false);
    mount(fixedFlowSource('p', AT), <BoardColumns board={setAside} />);
    const card = (id: string) => host.querySelector(`[data-task-id="${id}"]`)!;
    expect(card('p/t4').querySelector('[data-flow-blocked]')?.textContent).toBe('Set aside by the flow');
    expect(card('p/t4').textContent).not.toContain('Returned');
    expect(card('p/t5').querySelector('[data-flow-blocked]')).toBeNull();
    expect(card('p/t5').textContent).toContain('Returned · blocked');
    host.remove();
    // A missing run does not imply the step is still coming.
    mount(fixedFlowSource('p', AT), <TaskFlowSection flowKey="p" task={setAside.tasks[0]!} />);
    expect(host.querySelector('[data-flow-section="blocked"]')?.textContent).not.toContain('does not know at which step yet');
    host.remove();
    // A run the flow blocked ended on the step that blocked it.
    const ended = { ...setAside.tasks[0]!, flowRun: { ...runs.get(1)!, state: 'ended' as const } };
    mount(fixedFlowSource('p', AT), <TaskFlowSection flowKey="p" task={ended} />);
    expect(host.textContent).toContain('The flow set this task aside.');
    expect(host.textContent).not.toContain('Blocked');
    expect(host.textContent).toContain('Set aside at');
    expect(host.querySelector('[data-flow-stop]')).toBeNull();
    host.remove();
    mount(fixedFlowSource('p', AT), <TaskFlowSection flowKey="p" task={{ ...ended, flowRun: runs.get(1)! }} />);
    expect(host.textContent).not.toContain('Set aside at');
    expect(host.querySelector('[data-flow-stop]')).not.toBeNull();
  });

  it('gives a card its run line, with the went-back count and the whole sentence on hover', () => {
    mount(fixedFlowSource('p', AT), <FlowRunLine flowKey="p" run={runs.get(1)!} />);
    const run = host.querySelector('[data-flow-run]')!;
    expect(run.textContent).toBe('Waiting for Developer2');
    expect(run.getAttribute('title')).toBe('Flow lead-dev-review, step 2: Give it to Developer');
    expect(run.querySelector('[aria-label="Went back 2 times"]')).not.toBeNull();
  });

  it('says which plan limit a waiting give and a part wait for, on every place of the flow (t-15884)', () => {
    vi.useFakeTimers({ now: AT });
    try {
      let left = 80;
      const base = fixedFlowSource('p', AT);
      const source: FlowSource = { ...base, planLimit: (_flow, slot) => (slot === 'developer' ? { window: 'five_hour', resetsAtMs: AT + left * 60_000 } : undefined) };
      mount(source, <><FlowRunLine flowKey="p" run={runs.get(1)!} /><FlowRunLine flowKey="p" run={runs.get(5)!} />
        <TaskFlowSection flowKey="p" task={board.tasks[0]!} /><BoardFlowLine flowKey="p" tasks={board.tasks} onOpen={() => {}} /><FlowPage board={board} /></>);
      const lines = [...host.querySelectorAll('[data-flow-run]')].map((x) => x.textContent);
      expect(lines.slice(0, 2)).toEqual(['Plan limit, resets in 1 h 20 min2', 'Waiting for your review']);
      expect(host.querySelector('.flow-run')!.classList.contains('flow-run--plain')).toBe(true);
      expect(host.querySelector('dd[data-flow-plan-limit]')!.textContent).toContain('Developer: five-hour plan limit reached.');
      expect(host.querySelector('[data-flow-line] [data-flow-fact="0"]')!.textContent).toBe('Developer: plan limit, resets in 1 h 20 min');
      expect(host.querySelector('p[data-flow-plan-limit="developer"]')!.textContent).toContain('resets in 1 h 20 min');
      expect(host.querySelector('p[data-flow-plan-limit="reviewer"]')).toBeNull();
      // One clock for all of them, once a minute.
      expect(vi.getTimerCount()).toBe(1);
      left = 79;
      act(() => { vi.advanceTimersByTime(60_000); });
      expect(host.querySelector('[data-flow-run]')!.textContent).toBe('Plan limit, resets in 1 h 19 min2');
    } finally { vi.useRealTimers(); }
  });

  it('words a card of a flow beside the last one by its own flow (ADR-0169 Amendment D, t-11088 c1)', () => {
    const base = fixedFlowSource('p', AT);
    const beside = base.flow('p')!;
    const last = { ...beside, name: 'bugs', sha: 'ee'.repeat(32), flow: undefined };
    mount({ ...base, flow: () => last, flows: () => [beside, last] }, <><FlowRunLine flowKey="p" run={runs.get(1)!} />
      <TaskFlowSection flowKey="p" task={board.tasks[0]!} /></>);
    expect(host.querySelector('[data-flow-run]')!.getAttribute('title')).toBe('Flow lead-dev-review, step 2: Give it to Developer');
    expect(host.querySelector('[data-flow-section]')!.textContent).toContain('2 · Give it to Developer');
    expect(host.querySelector('[data-flow-stop="task"]')).not.toBeNull();
  });

  it('shows the Flow section with the note and the check’s output apart, and Stop for this task', () => {
    mount(fixedFlowSource('p', AT), <TaskFlowSection flowKey="p" task={board.tasks[0]!} />);
    const section = host.querySelector('[data-flow-section]')!;
    expect(section.textContent).toContain('2 · Give it to Developer');
    expect(section.textContent).toContain('Went back 2 times');
    expect(section.querySelector('.flow-output pre')!.textContent).toContain('41 passed; 1 failed');
    expect(section.querySelector('[data-flow-stop="task"]')).not.toBeNull();
    expect(splitNote('a')).toEqual(['a', undefined]);
  });

  it('takes the note and the output as the writer says them, a blank line in the note included (t-13522)', () => {
    const run = { ...runs.get(1)!, lastNote: 'First.\n\nSecond.\n\n1 failed', note: 'First.\n\nSecond.', checkOutput: '1 failed' };
    const parts = (el: Element) => [el.querySelector('.flow-output__head')?.textContent, el.querySelector('.flow-output pre')?.textContent, el.textContent?.includes('First.\n\nSecond.')];
    mount(fixedFlowSource('p', AT), <TaskFlowSection flowKey="p" task={{ ...board.tasks[0]!, flowRun: run }} />);
    expect(parts(host)).toEqual(['Check output', '1 failed', true]);
    host.remove();
    mount(fixedFlowSource('p', AT), <FlowNoteFold run={run} />);
    expect(parts(host)).toEqual(['Check output', '1 failed', true]);
    host.remove();
    mount(fixedFlowSource('p', AT), <FlowNoteFold run={{ ...run, checkOutput: undefined }} />);
    expect(parts(host)).toEqual([undefined, undefined, true]);
    host.remove();
    // An older writer says one text: as before.
    mount(fixedFlowSource('p', AT), <FlowNoteFold run={{ ...run, note: undefined, checkOutput: undefined }} />);
    expect(parts(host)).toEqual(['Note continued or check output', 'Second.\n\n1 failed', false]);
  });

  it('folds a card’s last note and the check’s output under its run line where the card has no Details (a machine’s own board, t-6003)', () => {
    mount(fixedFlowSource('p', AT), <BoardColumns board={board} />);
    const fold = host.querySelector<HTMLDetailsElement>('[data-task-id="p/t1"] [data-flow-note]')!;
    expect(fold.open).toBe(false);
    expect(fold.querySelector('summary')!.textContent).toBe('Last note');
    expect(fold.querySelector('p')!.textContent).toBe('The tests failed. Their output is below.');
    expect(fold.querySelector('.flow-output pre')!.textContent).toContain('41 passed; 1 failed');
    expect(host.querySelector('[data-task-id="p/t2"] [data-flow-note]')).toBeNull();
    host.remove();
    mount(fixedFlowSource('p', AT), <FlowNoteFold run={{ ...runs.get(1)!, lastNote: undefined }} />);
    expect(host.querySelector('[data-flow-note]')).toBeNull();
    host.remove();
    // An edge with the output and no note of its own: the output alone, in its box.
    mount(fixedFlowSource('p', AT), <FlowNoteFold run={{ ...runs.get(1)!, lastNote: '\n\nerror: 1 failed' }} />);
    expect(host.querySelector('[data-flow-note] p')).toBeNull();
    expect(host.querySelector('[data-flow-note] .flow-output pre')!.textContent).toBe('error: 1 failed');
    host.remove();
    mount(fixedFlowSource('p', AT), <TaskFlowSection flowKey="p" task={{ ...board.tasks[0]!, flowRun: { ...runs.get(1)!, lastNote: '\n\nerror: 1 failed' } }} />);
    expect(host.querySelector('[data-flow-section] .flow-output pre')!.textContent).toBe('error: 1 failed');
  });

  // t-15924: a machine's own board has no Details, so its card says the step in words and has Stop for this task.
  const step = (id: string) => host.querySelector(`[data-task-id="p/${id}"] [data-flow-card-step]`);
  const stopOf = (id: string) => host.querySelector<HTMLButtonElement>(`[data-task-id="p/${id}"] [data-flow-stop="task"]`);

  it('says on a card without Details until when its give waits for a plan limit, and only there', () => {
    const base = fixedFlowSource('p', AT);
    const source: FlowSource = { ...base, planLimit: (_flow, slot) => (slot === 'developer' ? { window: 'five_hour', resetsAtMs: AT + 80 * 60_000 } : undefined) };
    mount(source, <BoardColumns board={board} />);
    const limits = [...host.querySelectorAll('[data-flow-plan-limit]')];
    expect(limits.map((e) => e.closest('[data-task-id]')!.getAttribute('data-task-id'))).toEqual(['p/t1']);
    expect(limits[0]!.textContent).toContain('Developer');
    expect(step('t1')).not.toBeNull();
    host.remove();
    mount(base, <BoardColumns board={board} />);
    expect(host.querySelector('[data-flow-plan-limit]')).toBeNull();
  });

  it.each([['en', 'Step 2 · Give it to Developer'], ['tr', 'Adım 2 · ']])('says the step in words on a card without Details in %s', (language, words) => {
    setLanguage(language);
    mount(fixedFlowSource('p', AT), <BoardColumns board={board} />);
    expect(step('t1')!.textContent).toContain(words);
    // An ended run is on no step any more.
    expect(host.querySelector('[data-task-id="p/t3"] [data-flow-run]')).not.toBeNull();
    expect(step('t3')).toBeNull();
    expect(stopOf('t3')).toBeNull();
  });

  it('leaves the sentence out while a check runs, as the run line names its command, and says it when the check is paused or waits', () => {
    const at = (state: 'running' | 'paused' | 'waiting') => {
      host?.remove();
      mount(fixedFlowSource('p', AT), <BoardColumns board={{ ...board, tasks: [{ ...board.tasks[1]!, flowRun: { ...runs.get(2)!, state } }] }} />);
      return [host.querySelector('[data-flow-run]')!.textContent!.includes('cargo test'), step('t2')?.textContent, !!stopOf('t2')];
    };
    expect(at('running')).toEqual([true, undefined, true]);
    expect(at('paused')).toEqual([false, 'Step 4 · Check: cargo test', true]);
    expect(at('waiting')).toEqual([false, 'Step 4 · Check: cargo test', true]);
  });

  it('stops the flow for this card’s task only, after its one question, and says a refusal on the card', async () => {
    const stop = vi.fn(async () => { throw 'flow-refused-task-ended'; });
    mount({ ...fixedFlowSource('p', AT), stop }, <BoardColumns board={board} />);
    act(() => stopOf('t2')!.click());
    expect(stop).not.toHaveBeenCalled();
    const dialog = document.querySelector('[role="dialog"], dialog')!;
    expect(dialog.textContent).toContain('Read the auth flow');
    await act(async () => [...dialog.querySelectorAll('button')].find((b) => b.textContent === t('flow-stop-task'))!.click());
    expect(stop.mock.calls).toEqual([['p', DEMO_FLOW_SHA, 't2']]);
    expect(host.querySelector('[data-task-id="p/t2"] [role="alert"]')!.textContent).toBe('The flow is no longer running on this task.');
    expect(host.querySelector('[data-task-id="p/t1"] [role="alert"]')).toBeNull();
  });

  it('has neither where the window does not know the run’s own flow version, and no Stop for another person or a flow that is over', () => {
    const base = fixedFlowSource('p', AT);
    const shown = (source: FlowSource) => {
      host?.remove();
      mount(source, <BoardColumns board={board} />);
      return [!!step('t1'), !!stopOf('t1')];
    };
    expect(shown(base)).toEqual([true, true]);
    expect(shown(fixedFlowSource('p', AT, { sha: 'ab'.repeat(32) }))).toEqual([false, false]);
    expect(shown({ ...base, owner: () => false })).toEqual([true, false]);
    expect(shown({ ...base, stop: undefined })).toEqual([true, false]);
    expect(shown(fixedFlowSource('p', AT, { state: 'stopped' }))).toEqual([true, false]);
    host.remove();
    mount(base, <BoardColumns board={{ ...board, tasks: [{ ...board.tasks[0]!, id: 'p/t1', taskId: 'local:t1' }] }} />);
    expect(stopOf('t1')).toBeNull();
  });

  it('leaves both to the details on a card that has them', () => {
    mount(fixedFlowSource('p', AT), <BoardEditContext.Provider value={{ read: vi.fn(), edit: vi.fn() } as unknown as NonNullable<React.ContextType<typeof BoardEditContext>>}>
      <BoardColumns board={{ ...board, shared: true }} /></BoardEditContext.Provider>);
    expect(host.querySelector('[data-task-id="p/t1"] button[aria-label^="Details for"]')).not.toBeNull();
    expect(step('t1')).toBeNull();
    expect(stopOf('t1')).toBeNull();
  });

  it('does not present the second paragraph as confirmed check output in either view', () => {
    const run = { ...runs.get(1)!, lastNote: 'First paragraph.\n\nSecond paragraph.\n\nMore text.' };
    for (const node of [<FlowNoteFold run={run} />, <TaskFlowSection flowKey="p" task={{ ...board.tasks[0]!, flowRun: run }} />]) {
      mount(fixedFlowSource('p', AT), node);
      expect(host.textContent).toContain('First paragraph.');
      expect(host.querySelector('.flow-output__head')!.textContent).toBe('Note continued or check output');
      expect(host.querySelector('.flow-output pre')!.textContent).toBe('Second paragraph.\n\nMore text.');
      host.remove();
    }
  });

  // ADR-0169 Amendment A (agent-224): a card's last note is untrusted (a check's output tail), so it is drawn as plain text on both kinds of
  // board: no link, markup or element from it.
  it('draws a last note and a check’s output as plain text only, in the fold and in the Flow section', () => {
    const lastNote = '<a href="https://example.test">go</a> **bold** <img src=x>\n\n<script>x()</script> [link](https://example.test)';
    const run = { ...runs.get(1)!, lastNote };
    for (const node of [<FlowNoteFold run={run} />, <TaskFlowSection flowKey="p" task={{ ...board.tasks[0]!, flowRun: run }} />]) {
      mount(fixedFlowSource('p', AT), node);
      expect(host.querySelectorAll('a, img, script, strong').length).toBe(0);
      expect(host.textContent).toContain('<a href="https://example.test">go</a> **bold** <img src=x>');
      expect(host.querySelector('.flow-output pre')!.textContent).toBe('<script>x()</script> [link](https://example.test)');
      host.remove();
    }
  });

  // F518990: "Checking" says a check is out (`running`); a run that only stands at its check waits.
  it('says a check only while one is out', () => {
    mount(fixedFlowSource('p', AT), <><FlowRunLine flowKey="p" run={{ ...runs.get(2)!, state: 'running' }} />
      <FlowRunLine flowKey="p" run={{ ...runs.get(2)!, state: 'waiting' }} /></>);
    const [running, waiting] = [...host.querySelectorAll('[data-flow-run]')];
    expect(running!.textContent).toBe('Checking: cargo test');
    expect(running!.className).toContain('flow-run--working');
    expect(waiting!.textContent).toBe('Waiting');
    expect(waiting!.className).toContain('flow-run--plain');
    expect(waiting!.getAttribute('title')).toBe('Flow lead-dev-review, step 4: Check:');
  });

  it('gives a board’s dialog a Flow tab, after Team, where flows are offered, and opens it from the flow line (t-6003)', () => {
    mount(fixedFlowSource('p', AT), <BoardView board={board} onClose={() => {}} />);
    const tabs = () => [...document.querySelectorAll('[data-project-tab]')].map((x) => x.getAttribute('data-project-tab'));
    expect(tabs()).toEqual(['tasks', 'flow', 'workspaces']);
    act(() => document.querySelector<HTMLButtonElement>('[data-flow-open]')!.click());
    expect(document.querySelector('[data-project-tab="flow"]')!.getAttribute('aria-selected')).toBe('true');
    expect(document.querySelector('[data-flow-page]')!.getAttribute('data-flow-page')).toBe('enabled');
    host.remove(); document.body.innerHTML = '';
    mount({ ...fixedFlowSource('p', AT), offered: () => false }, <BoardView board={board} onClose={() => {}} />);
    expect(tabs()).toEqual(['tasks', 'workspaces']);
  });

  it('draws the Flow page: the steps with the tasks at each, the tasks in the flow, the parts and the machines', () => {
    mount(fixedFlowSource('p', AT), <FlowPage board={board} />);
    expect(host.querySelector('[data-flow-page]')!.getAttribute('data-flow-page')).toBe('enabled');
    expect(host.querySelector('[data-flow-step="give-developer"]')!.textContent).toContain('1 here');
    expect(host.querySelector('[data-flow-step="tests"]')!.textContent).toContain('1 here');
    expect(host.querySelectorAll('.flow-task')).toHaveLength(2);
    expect([...host.querySelectorAll('[data-flow-machine]')].map((m) => m.getAttribute('data-flow-machine'))).toEqual(['give_and_check', 'give', 'off']);
  });

  it.each(['en', 'tr'])('gives the next step for the available machines in %s', lang => {
    setLanguage(lang);
    const base = fixedFlowSource('p', AT);
    const m = { id: 'win', name: 'Work', online: true, choice: 'off' as const };
    const show = (machines: ReturnType<FlowSource['machines']>, extra: Partial<FlowSource> = {}) => {
      mount({ ...base, flow: () => undefined, machines: () => machines, ...extra }, <FlowPage board={board} />);
      const words = host.querySelector('[data-flow-page]')?.textContent ?? '';
      expect(words).not.toContain('flow =');
      host.remove();
      return words;
    };
    expect(show([])).toContain(t('flow-none-machine'));
    expect(show([{ ...m, online: false }])).toContain(t('flow-none-offline'));
    expect(show([{ ...m, unsupported: true }])).toContain(t('flow-none-upgrade'));
    expect(show([m], { away: true })).toContain(t('link-offline'));
    expect(show([{ ...m, awaiting: true }])).toContain(t('flow-none-waiting'));
    expect(show([m])).toContain(t('flow-none-allow'));
    expect(show([m, { ...m, id: 'other', choice: 'give' }])).toContain(t('flow-none-owner'));
    expect(show([m], { owner: () => false, enable: undefined })).toContain(t('flow-none-member'));
    expect(show([m], { enable: undefined })).toContain(t('flow-none-sign'));
    expect(show([m], { offered: () => false })).toBe('');
  });

  it('says there is no flow yet', () => {
    mount(fixedFlowSource('other', AT), <FlowPage board={board} />);
    expect(host.querySelector('[data-flow-page]')!.getAttribute('data-flow-page')).toBe('none');
    expect(host.textContent).toContain('No flow yet');
  });
  it.each([true, false])('shows a known pause reason under just its task on the phone (phone=%s)', (phone) => {
    const paused = { ...runs.get(2)!, state: 'paused', pausedWhy: 'checkout' } as const;
    const tasks = [
      { ...board.tasks[0]!, flowRun: { ...paused, pausedWhy: undefined } },
      { ...board.tasks[1]!, flowRun: paused },
    ];
    mount(fixedFlowSource('p', AT), <FlowPage board={{ ...board, tasks }} phone={phone} />);
    const rows = host.querySelectorAll('.flow-task');
    expect(rows[0]!.querySelector('[data-flow-pause-reason]')).toBeNull();
    expect(rows[1]!.querySelector('[data-flow-run]')!.getAttribute('title')).toContain(pauseExplanation(paused));
    expect(rows[1]!.querySelector('[data-flow-pause-reason]')?.textContent).toBe(phone ? pauseExplanation(paused) : undefined);
  });

  it('sets a flow up and changes it on a phone too, with Stop flow across the page (t-17060)', () => {
    mount({ ...fixedFlowSource('p', AT), enable: async () => {} }, <FlowPage board={board} phone />);
    expect(host.querySelector('[data-flow-change] button')?.textContent).toBe('Change…');
    expect(host.querySelectorAll('[data-flow-stop="flow"]')).toHaveLength(1);
  });
});

describe('a flow at its limits (t-6579)', () => {
  it('says a running flow reached a limit in words and in the warning tone, on the line and on the page', () => {
    mount(fixedFlowSource('p', AT, { used: { tasks: 10, checksThisHour: 20 } }), <><BoardFlowLine flowKey="p" tasks={board.tasks} onOpen={() => {}} /><FlowPage board={board} /></>);
    const facts = host.querySelector('.flow-line__facts')!;
    expect(facts.classList.contains('flow-line__facts--full')).toBe(true);
    expect(facts.textContent).toContain('all 10 tasks taken · all 20 checks of this hour used');
    const full = host.querySelectorAll('[data-flow-use-full]');
    expect(full).toHaveLength(2);
    for (const use of full) {
      expect(use.querySelector('.flow-use__bar--full')).not.toBeNull();
      expect(use.textContent).toContain('Limit reached');
    }
  });

  it('keeps the plain tone one short of a limit, and while paused (the paused line says it)', () => {
    mount(fixedFlowSource('p', AT, { used: { tasks: 9, checksThisHour: 19 } }), <><BoardFlowLine flowKey="p" tasks={board.tasks} onOpen={() => {}} /><FlowPage board={board} /></>);
    expect(host.querySelector('.flow-line__facts--full')).toBeNull();
    expect(host.querySelector('[data-flow-use-full]')).toBeNull();
    host.remove();
    mount(fixedFlowSource('p', AT, { state: 'budget_spent', used: { tasks: 10, checksThisHour: 20 } }), <FlowPage board={board} />);
    expect(host.querySelector('[data-flow-use-full]')).toBeNull();
    // Paused, its checks of this hour still count: the row stays.
    expect(host.querySelectorAll('[data-flow-use]')).toHaveLength(3);
  });

  it('shows only the task limit after Stop if the writer never reported a count', () => {
    const source = fixedFlowSource('p', AT, { state: 'stopped' });
    mount(source, <FlowPage board={{ ...board, tasks: [] }} />);
    const row = host.querySelector('[data-flow-use]')!;
    expect(row.textContent).toContain(t('flow-use-up-to', { limit: source.flow('p')!.limits.tasks }));
    expect(row.querySelector('progress')).toBeNull();
  });

  it('keeps the reported total after Stop even with no cards left', () => {
    const source = fixedFlowSource('p', AT, { state: 'stopped', used: { tasks: 1 } });
    mount(source, <FlowPage board={{ ...board, tasks: [] }} />);
    expect(host.querySelector<HTMLProgressElement>('[data-flow-use] progress')?.value).toBe(1);
  });

  it('drops this hour\'s checks from the page once the flow stopped or ended', () => {
    for (const state of ['stopped', 'expired'] as const) {
      mount(fixedFlowSource('p', AT, { state }), <FlowPage board={board} />);
      const uses = [...host.querySelectorAll('[data-flow-use]')].map((u) => u.textContent);
      expect(uses).toHaveLength(2);
      expect(uses.join(' ')).not.toContain('Checks this hour');
      host.remove();
    }
  });
});

describe('several flows on a board (ADR-0169 Amendment D, t-11088 c2)', () => {
  const three = (stop = vi.fn(async () => {})) => {
    const base = fixedFlowSource('p', AT);
    const bugs = base.flow('p')!;
    const features = { ...bugs, name: 'features', sha: 'cd'.repeat(32), state: 'budget_spent' as const };
    const review = { ...bugs, name: 'review-only', sha: 'ef'.repeat(32) };
    return { source: { ...base, stop, flow: () => review, flows: () => [bugs, features, review] }, bugs, features, review, stop };
  };

  it('the board\'s line names each flow in force with its state, and Open; each is stopped on the Flow page', () => {
    const { source } = three();
    mount(source, <BoardFlowLine flowKey="p" tasks={board.tasks} onOpen={() => {}} />);
    const line = host.querySelector('[data-flow-line]')!;
    expect(line.getAttribute('data-flow-line')).toBe('many');
    expect(line.textContent).toContain('3 flows');
    expect([...line.querySelectorAll('[data-flow-line-flow]')].map((e) => e.textContent)).toEqual(['lead-dev-reviewRunning', 'featuresPaused', 'review-onlyRunning']);
    expect(line.classList.contains('flow-line--paused')).toBe(true);
    expect(line.querySelector('[data-flow-open]')).not.toBeNull();
    expect(line.querySelector('[data-flow-stop]')).toBeNull();
  });

  it('the board\'s line says which of them do nothing on a machine, once for flows it is alike for (t-17060)', () => {
    const { source, bugs, features, review } = three();
    const lines = (untrusted: (flow: ProjectFlow) => readonly string[], signer: (f: ProjectFlow) => string = () => 'web-me') => {
      const flows = [bugs, { ...features, state: 'enabled' as const }, review].map((f) => ({ ...f, signer: signer(f) }));
      mount({ ...source, flows: () => flows, untrusted }, <BoardFlowLine flowKey="p" tasks={[]} onOpen={() => {}} />);
      return [...host.querySelectorAll('[data-flow-line-untrusted]')].map((e) => e.textContent);
    };
    expect(lines(() => [])).toEqual([]);
    expect(host.querySelector('[data-flow-untrusted]')).toBeNull();
    expect(lines((f) => (f.name === 'features' ? ['Laptop'] : []))).toEqual(['“features”: Laptop doesn’t trust the device this flow was signed on, so the flow does nothing there.']);
    expect(host.querySelector('[data-flow-line=many][data-flow-untrusted]')).not.toBeNull();
    const all = () => ['Laptop', 'Server'];
    expect(lines(all)).toEqual(['3 flows (lead-dev-review, features, and review-only) were signed on a device that isn’t trusted by Laptop and Server, so they do nothing there.']);
    // Signed on two devices: a sentence for each.
    expect(lines(all, (f) => (f.name === 'features' ? 'web-other' : 'web-me')).map((l) => l!.slice(0, 12))).toEqual(['2 flows (lea', '“features”: ']);
  });

  it('says that a flow no machine works for stands still, on the line and the page, and a paused one is paused (t-17129)', () => {
    const { source, bugs, features } = three();
    const still = (one: boolean, stands: (f: ProjectFlow) => boolean) => {
      const flows = one ? [bugs] : [bugs, features];
      mount({ ...source, flow: () => bugs, flows: () => flows, standsStill: stands }, <><BoardFlowLine flowKey="p" tasks={[]} onOpen={() => {}} /><FlowPage board={{ ...board, tasks: [] }} /></>);
      return [...host.querySelectorAll('.kit-pill')].map((e) => [e.textContent, e.classList.contains('kit-tone-working')]);
    };
    expect(still(true, () => true).slice(0, 2)).toEqual([['Standing still', false], ['Standing still', false]]);
    expect(still(true, () => false).slice(0, 2)).toEqual([['Running', true], ['Running', true]]);
    // The one at its limits is paused, whatever its machines say.
    expect(still(false, () => true).map(([word]) => word)).toEqual(['Standing still', 'Paused', 'Standing still', 'Paused', 'Standing still']);
  });

  it('tells flows of one name apart by what they take, and only those (t-17129)', () => {
    const { source, bugs, review } = three();
    const taking = (sha: string, label?: string): ProjectFlow => ({ ...bugs, sha: sha.repeat(32), flow: { ...bugs.flow!, steps: bugs.flow!.steps.map((s) => (s.kind === 'take' ? { ...s, label } : s)) } });
    const told = (flows: ProjectFlow[], untrusted?: (f: ProjectFlow) => readonly string[]) => {
      mount({ ...source, flow: () => flows[0], flows: () => flows, untrusted }, <><BoardFlowLine flowKey="p" tasks={[]} onOpen={() => {}} /><FlowPage board={board} /></>);
      return [...host.querySelectorAll('[data-flow-line] [data-flow-told]')].map((e) => e.textContent);
    };
    const a = taking('01', 'bug'), b = taking('02'), none = { ...taking('03'), flow: undefined };
    expect(told([a, review])).toEqual([]);
    expect(told([a, b, review])).toEqual(['· bug', '· To do']);
    expect(host.querySelectorAll('[data-flow-list] [data-flow-told]')).toHaveLength(2);
    // Its steps are not known here: nothing is made up.
    expect(told([a, none])).toEqual(['· bug']);
    // True of one of two: the sentence says of which.
    told([a, b], (f) => (f === a ? ['Laptop'] : []));
    expect(host.querySelector('[data-flow-line-untrusted]')!.textContent).toMatch(/^“lead-dev-review · bug”: Laptop doesn’t trust/);
  });

  it('puts the hourly limit first on narrow rows and never invents usage for an earlier flow', () => {
    const { source, bugs, features, review } = three();
    const flows = () => [bugs, { ...features, used: { tasks: 2, checksThisHour: 7 } }, { ...review, known: 'runs' as const }];
    mount({ ...source, flows }, <FlowPage board={board} />);
    const rows = [...host.querySelectorAll('.flow-list__brief')];
    expect(rows.map((row) => row.firstElementChild?.textContent)).toEqual([
      'Checks per hour: 20', 'Checks this hour: 7/20', 'set up before this window opened',
    ]);
    expect(rows[2]?.children).toHaveLength(1);
  });

  it('the Flow page lists them, shows the one enabled last, shows another when chosen, and stops each by its own hash', async () => {
    const { source, bugs, review, stop } = three();
    mount(source, <FlowPage board={board} />);
    const rows = [...host.querySelectorAll('[data-flow-list-row]')];
    expect(host.querySelector('[data-flow-list]')?.closest('section')?.getAttribute('aria-label')).toBe('3 flows in force');
    expect(rows.map((r) => r.querySelector('b')?.textContent)).toEqual(['lead-dev-review', 'features', 'review-only']);
    expect(host.querySelector('[data-flow-chosen]')?.getAttribute('data-flow-chosen')).toBe(review.sha);
    expect(rows[2]!.querySelector('[aria-pressed="true"]')).not.toBeNull();
    act(() => rows[0]!.querySelector<HTMLButtonElement>('button[aria-pressed]')!.click());
    expect(host.querySelector('[data-flow-chosen]')?.getAttribute('data-flow-chosen')).toBe(bugs.sha);
    // The chosen flow's page: its tasks (the board's cards run the demo flow, the first one's hash).
    expect(host.textContent).toContain('Keep the cookie');
    // A flow paused at its budget still occupies a place and can be stopped.
    expect(rows[1]!.querySelector('[data-flow-stop="flow"]')).not.toBeNull();
    act(() => rows[2]!.querySelector<HTMLButtonElement>('[data-flow-stop="flow"]')!.click());
    expect(document.body.textContent).toContain('Stop the flow review-only?');
    const confirm = [...document.querySelectorAll('button')].find((b) => b.textContent === 'Stop flow')!;
    await act(async () => confirm.click());
    expect(stop).toHaveBeenCalledWith('p', review.sha, undefined);
  });

  it('with one flow in force there is no list, as before', () => {
    const base = fixedFlowSource('p', AT);
    mount({ ...base, flows: () => [base.flow('p')!] }, <FlowPage board={board} />);
    expect(host.querySelector('[data-flow-list]')).toBeNull();
    expect(host.querySelector('[data-flow-chosen]')).not.toBeNull();
  });
});

it.each(['en', 'tr'])('distinguishes a stopped flow from a budget pause on the card and in its details (%s)', (lang) => {
  setLanguage(lang);
  const run = { ...runs.get(1)!, state: 'paused' as const, pausedWhy: 'stopped' as const };
  mount(fixedFlowSource('p', AT, { state: 'stopped' }), <>
    <FlowRunLine flowKey="p" run={run} />
    <TaskFlowSection flowKey="p" task={{ ...board.tasks[0]!, flowRun: run, review: { state: 'pending' } }} />
  </>);
  expect(host.querySelector('[data-review-flow]')?.textContent).not.toContain(t('flow-run-paused'));
  expect(host.querySelector('[data-flow-run]')?.textContent).toContain(lang === 'tr' ? 'Akış durduruldu' : 'The flow was stopped');
  expect(host.querySelector('[data-flow-section]')?.textContent).toContain(t('flow-state-stopped'));
  expect(host.textContent).not.toContain(t('flow-pause-label'));
  expect(host.querySelector('[data-flow-pause-reason]')?.textContent).toBe(t('flow-pause-stopped'));
});

it('keeps the short label and step title, and explains the pause in both the title and open card', () => {
  const run = { ...runs.get(1)!, state: 'paused' as const, pausedWhy: 'lost' as const };
  mount(fixedFlowSource('p', AT), <>
    <FlowRunLine flowKey="p" run={run} />
    <TaskFlowSection flowKey="p" task={{ ...board.tasks[0]!, flowRun: run }} />
  </>);
  const line = host.querySelector<HTMLElement>('[data-flow-run]')!;
  expect(line.textContent).toContain('The flow is paused');
  expect(line.title).toContain('Flow lead-dev-review, step 2');
  const why = host.querySelector('[data-flow-pause-reason]')?.textContent;
  expect(why).toMatch(/result.*check.*again/s);
  expect(line.title).toContain(why);
});

it('does not guess at the reason on an older paused card', () => {
  const run = { ...runs.get(1)!, state: 'paused' as const };
  mount(fixedFlowSource('p', AT), <>
    <FlowRunLine flowKey="p" run={run} />
    <TaskFlowSection flowKey="p" task={{ ...board.tasks[0]!, flowRun: run }} />
  </>);
  expect(host.querySelector('[data-flow-pause-reason]')).toBeNull();
  expect(host.querySelector('[data-flow-run]')?.getAttribute('title')).toBe('Flow lead-dev-review, step 2: Give it to Developer');
});

it('explains a pause without Details, even without a last note', () => {
  const run = { ...runs.get(2)!, state: 'paused' as const, pausedWhy: 'lost' as const };
  mount(fixedFlowSource('p', AT), <FlowNoteFold run={run} />);
  expect(host.querySelector('[data-flow-pause-reason]')?.textContent).toContain('repeats that check');
  expect(host.querySelector('details')).toBeNull();
});

it('has words in both languages for every known cause and only while paused', () => {
  const run = runs.get(2)!;
  try {
    for (const word of ['tasks', 'steps', 'checks', 'expired', 'lost', 'stopped', 'inconsistent', 'refused', 'confinement', 'checkout', 'start']) {
      const pausedWhy = pauseReason(word);
      expect(pausedWhy).toBe(word);
      expect(pauseExplanation({ ...run, pausedWhy })).toBeUndefined();
      const paused = { ...run, state: 'paused' as const, pausedWhy };
      setLanguage('en');
      const en = pauseExplanation(paused);
      expect(en).toContain('owner');
      setLanguage('tr');
      expect(pauseExplanation(paused)).not.toBe(en);
      expect(pauseExplanation(paused)).not.toContain('flow-pause-');
    }
  } finally { setLanguage('en'); }
});

describe('giving a card back to its flow', () => {
  const fields = { releaseReason: 'blocked', releasedBy: 'flow' };
  const task = { ...board.tasks[2]!, fields };
  const read = async () => ({ history: [] });

  it.each([
    ['en', 0, 'Give back to the flow'],
    ['tr', STAGE_TODO, 'Akışa geri ver'],
  ] as const)('sends To do from both places even at the same stage (%s)', async (language, stage, label) => {
    setLanguage(language);
    const edit = vi.fn(async () => {});
    const card = { ...task, fields: { ...fields, stage }, flowRun: stage ? undefined : task.flowRun };
    const api = { stage: true, edit, read };
    const writer = stage ? { writer: { id: 'n', name: 'Local' } } : { shared: true };
    mount(fixedFlowSource('p', AT), <BoardEditContext.Provider value={stage ? { machine: () => api } : api}>
      <BoardColumns board={{ ...board, ...writer, tasks: [card] }} />
    </BoardEditContext.Provider>);
    const press = async (parent: Element) => {
      const button = parent.querySelector<HTMLButtonElement>('[data-flow-return]')!;
      expect(button?.textContent).toBe(label);
      await act(async () => button.click());
      expect(edit).toHaveBeenCalledExactlyOnceWith('p', { change: { taskId: 't3', stage: STAGE_TODO } });
      edit.mockClear();
    };
    const row = host.querySelector('[data-task-id="p/t3"]')!;
    expect(row.querySelector('[data-flow-blocked]')?.textContent).toBe(language === 'tr' ? 'Akış kenara ayırdı' : 'Set aside by the flow');
    expect(row.closest('[data-column]')?.getAttribute('data-column')).toBe(stage ? 'todo' : 'backlog');
    await press(row);
    await act(async () => row.querySelector<HTMLButtonElement>('[data-task-select]')!.click());
    await press(document.querySelector('[data-board-task-dialog] [data-flow-section]')!);
  });

  const editable = { read, stage: true, edit: async () => {} };
  it.each([
    ['read only', { read, stage: true }, false],
    ['no stage support', { read, edit: editable.edit }, false],
    ['frozen', editable, true],
    ['offline', { ...editable, away: true }, false],
  ] as const)('hides both buttons when the card cannot move (%s)', async (_, value, frozen) => {
    mount(fixedFlowSource('p', AT), <BoardEditContext.Provider value={value}>
      <BoardColumns board={{ ...board, shared: true, frozen, tasks: [task] }} />
    </BoardEditContext.Provider>);
    expect(host.querySelector('[data-flow-blocked]')).toBeTruthy();
    expect(host.querySelector('[data-flow-return]')).toBeNull();
    await act(async () => host.querySelector<HTMLButtonElement>('button[aria-label^="Details for"]')!.click());
    expect(document.querySelector('[data-board-task-dialog] [data-flow-blocked]')).toBeTruthy();
    expect(document.querySelector('[data-flow-return]')).toBeNull();
  });

  it('excludes claimed, ordinary and agent-released cards', () => {
    const tasks = [{ ...board.tasks[0]!, fields }, board.tasks[2]!,
      { ...task, id: 'p/t4', taskId: 't4', fields: { ...fields, releasedBy: 'agent-3' } }];
    mount(fixedFlowSource('p', AT), <BoardEditContext.Provider value={{ stage: true, edit: async () => {} }}>
      <BoardColumns board={{ ...board, shared: true, tasks }} />
    </BoardEditContext.Provider>);
    expect(host.querySelectorAll('[data-task-id]')).toHaveLength(3);
    expect(host.querySelector('[data-flow-return]')).toBeNull();
  });
});

// t-15686: Needs you's Open flow leads to the flow it named, with the focus on what gives it more time, once.
describe('the Flow page opened for a flow that ends', () => {
  const open = (state: ProjectFlow['state'], asked: string) => {
    const base = fixedFlowSource('p', AT), first = { ...base.flow('p')!, sha: 'aa', name: 'bugs' }, second = { ...first, sha: 'bb', name: 'docs', state };
    const landed = vi.fn();
    const source = { ...base, flow: () => second, flows: () => (state === 'enabled' ? [first, second] : [first]) };
    const page = (at?: { at: string; sha: string }) => mount(source, <FlowEnds.Provider value={{ ends: [], onOpen: () => {}, ...(at ? { asked: at } : {}), onLanded: landed }}><FlowPage board={board} /></FlowEnds.Provider>);
    page({ at: flowKey(board)!, sha: asked });
    return { landed, chosen: () => document.querySelector('[data-flow-chosen]')?.getAttribute('data-flow-chosen'), focused: () => document.activeElement?.closest('[data-flow-change]') !== null && document.activeElement?.tagName === 'BUTTON' };
  };
  it.each([['enabled', 'aa'], ['enabled', 'bb'], ['expired', 'bb']] as const)('%s, asked for %s', (state, sha) => {
    const p = open(state, sha);
    expect(p.chosen()).toBe(sha);
    expect(p.focused()).toBe(true);
    expect(p.landed).toHaveBeenCalled();
  });
  it('a flow that is gone leaves the page as it opened', () => {
    const p = open('enabled', 'cc');
    expect(p.chosen()).toBe('bb');
    expect(p.focused()).toBe(false);
    expect(p.landed).toHaveBeenCalled();
  });
});

// t-18336: a machine's own board opened from a flow's notice stands on its Flow page.
it('a project dialog opens on the tab asked for', () => {
  mount(fixedFlowSource('p', AT), <BoardView board={board} start="flow" onClose={() => {}} />);
  expect(document.querySelector('[data-project-tab="flow"]')?.getAttribute('aria-selected')).toBe('true');
  expect(document.querySelector('[data-flow-page]')).not.toBeNull();
});

it('opens flow permission on the Flow page and keeps a separate way to the machine', async () => {
  setLanguage('en');
  mount(fixedFlowSource('p', AT), <FlowPage board={board} />);
  const row = host.querySelector('[data-flow-machine="give"]')!;
  const manage = row.querySelector<HTMLButtonElement>('button[aria-label="Manage Windows PC"]')!;
  expect(manage).toBeTruthy();
  await act(async () => manage.click());
  expect(row.textContent).toContain('agora node flow give_and_check');
  expect(row.querySelector('a')?.getAttribute('href')).toContain('winpc');
  await act(async () => manage.click());
  expect(row.textContent).not.toContain('agora node flow give_and_check');
});
