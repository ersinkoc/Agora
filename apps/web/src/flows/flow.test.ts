import { afterEach, describe, expect, it } from 'vitest';
import { setLanguage, t } from '../i18n';
import { commandLine, edgePhrase, flowOverlap, isBackEdge, loopPhrase, runPhrase, slotWord, stepSentence, type Flow } from './flow';
import { readFlow } from './flowRead';
import { LEAD_DEV_REVIEW_TOML } from './flowTemplate';
import { LEAD_DEV_REVIEW as F, LEAD_DEV_REVIEW_BINDINGS as B } from './flowDemo';

afterEach(() => { setLanguage('en'); });

describe('a flow in words (t-6005)', () => {
  it.each(['en', 'tr'])('uses exact time, a sample rather than a fixed route, and neutral history in %s', (lang) => {
    setLanguage(lang);
    const short = structuredClone(F);
    short.steps[2] = { id: 'w', kind: 'wait', on: 'reported', seconds: 61, next: { to: 3 }, timeout: { to: 0 } };
    expect(stepSentence(short, 2).sub).toContain(lang === 'tr' ? '61 sn' : '61 s');
    expect(stepSentence(short, 2).sub).toContain(lang === 'tr' ? 'lidere bildir' : 'notify the leader');
    const check = short.steps[3]!;
    if (check.kind !== 'check') throw new Error('check');
    check.timeoutS = 1;
    expect(stepSentence(short, 3).sub).toContain(lang === 'tr' ? '1 sn' : '1 s');
    expect(t('flow-none-line')).toContain(lang === 'tr' ? 'Örneğin' : 'For example');
    expect(t('flow-word-given_back')).toBe(lang === 'tr' ? 'Geri verildi.' : 'Given back.');
    expect(t('flow-word-gone')).toBe(lang === 'tr' ? 'Kart akıştan çıktı.' : 'The task left the flow.');
  });

  it('says each step of the template as a sentence, with slots as plain words', () => {
    expect(stepSentence(F, 0, B)).toMatchObject({ text: 'Take the next task labelled “flow” from To do', sub: 'by the board’s order' });
    expect(stepSentence(F, 1, B).text).toBe('Give it to Developer');
    expect(stepSentence(F, 2, B)).toMatchObject({ text: 'Wait until it is reported', sub: 'if the agent gives it back: set unreported work aside and notify the leader' });
    expect(stepSentence(F, 3, B)).toMatchObject({ text: 'Check:', code: 'cargo test', sub: 'in the project folder, at most 10 min, on the machine of the agent that holds it' });
    expect(stepSentence(F, 4, B).arms).toEqual({
      passed: 'go on to 6',
      failed: 'back to 2 with “The tests failed. Their output is below.” and the check’s output',
      passedLoop: undefined,
      failedLoop: 'at most 3 times, then set unreported work aside and notify the leader',
    });
    expect(stepSentence(F, 5, B)).toMatchObject({ text: 'Give it to Reviewer', sub: 'never to an agent that worked on it' });
    expect(stepSentence(F, 7, B)).toMatchObject({ text: 'Wait for your Review decision', sub: 'only you accept or return it; returned: this task leaves the flow' });
    expect(stepSentence(F, 8, B)).toMatchObject({ text: 'Tell the leader “A task passed its review.”', then: 'then the next task' });
  });

  it('never shows a slot’s file name: unbound it reads as plain words, bound to an agent as its name', () => {
    expect(slotWord('code_reviewer.two')).toBe('Code reviewer two');
    expect(slotWord('developer', [{ slot: 'developer', agent: { node: 'build', agent: 'a1', name: 'claude · violet' } }])).toBe('claude · violet');
    expect(stepSentence(F, 1).text).toBe('Give it to Developer');
    setLanguage('tr');
    expect(slotWord('developer')).toBe('Geliştirici');
    expect(slotWord('reviewer')).toBe('İnceleyen');
    expect(slotWord('code_reviewer.two')).toBe('Code reviewer two');
  });

  it('knows a back edge from a forward one and from an edge to a Take', () => {
    expect(isBackEdge(F, 4, { to: 1 })).toBe(true);
    expect(isBackEdge(F, 4, { to: 4 })).toBe(true);
    expect(isBackEdge(F, 4, { to: 5 })).toBe(false);
    expect(isBackEdge(F, 8, { to: 0 })).toBe(false);
    expect(edgePhrase(F, 8, { to: 0 })).toBe('the next task');
    expect(loopPhrase(F, 4, { to: 1, max: 5, exhausted: { to: 8 } })).toBe('at most 5 times, then go on to 9');
  });

  it('says a step that jumps, a metric, a wait with a time and a Go on', () => {
    const f: Flow = { name: 'x', slots: ['dev'], steps: [
      { id: 'a', kind: 'take', column: 'blocked', label: 'ui', next: { to: 1 } },
      { id: 'b', kind: 'wait', on: 'review_decided', seconds: 3600, next: { to: 2 }, timeout: { to: 4, note: 'Too slow.' } },
      { id: 'c', kind: 'check', argv: ['npm', 'run', 'cover age'], dir: 'web', timeoutS: 90, env: [], metric: { after: 'Lines:', atLeast: 80 }, next: { to: 3 } },
      { id: 'd', kind: 'branch', ifTrue: { to: 5 }, ifFalse: { to: 4 } },
      { id: 'e', kind: 'move', column: 'doing', next: { to: 6 } },
      { id: 'f', kind: 'ask', on: 'go_on', text: 'Ship it?', next: { to: 6 }, returned: { to: 0 } },
      { id: 'g', kind: 'message', to: { slot: 'dev' }, text: 'Done.', next: { to: 0 } },
    ] };
    expect(stepSentence(f, 0).text).toBe('Take the next task labelled “ui” from Blocked');
    expect(stepSentence(f, 1)).toMatchObject({ text: 'Wait until its Review is decided', sub: 'after 60 min: go on to 5 with “Too slow.”' });
    expect(stepSentence(f, 2)).toMatchObject({ code: 'npm run "cover age"', sub: 'in web, at most 90 s, on the machine of the agent that holds it · passes when the number after “Lines:” is at least 80' });
    expect(stepSentence(f, 4)).toMatchObject({ text: 'Move it to Doing', then: 'then go on to 7' });
    expect(stepSentence(f, 5)).toMatchObject({ text: 'Ask you “Ship it?”', sub: 'Go on or Stop; stopped: the next task' });
    expect(stepSentence(f, 6).text).toBe('Tell Dev “Done.”');
    expect(commandLine(['a', ''])).toBe('a ""');
  });
});

describe('a card’s run line (t-6005)', () => {
  const run = (stepId: string, extra: Partial<Parameters<typeof runPhrase>[1]> = {}) => runPhrase(F, { name: F.name, sha: 'ab', stepId, loopCount: 0, state: 'waiting', ...extra }, B);
  it('shows hidden characters in a running check exactly as in the step preview', () => {
    const source = LEAD_DEV_REVIEW_TOML.replace('argv = ["cargo", "test"]', 'argv = ["cargo", "te\\u202Est"]');
    const read = readFlow(new TextEncoder().encode(source));
    if (!read.ok) throw new Error(read.error.code);
    const code = stepSentence(read.flow, 3).code;
    expect(code).toBe('cargo te\\u{202e}st');
    const run = runPhrase(read.flow, { name: read.flow.name, sha: 'ab', stepId: 'tests', loopCount: 0, state: 'running' });
    expect(run.text).toBe('Checking: ' + code);
  });
  it('says that a report handed in waits for the person where the flow waits for the decision (t-15886)', () => {
    const read = readFlow(new TextEncoder().encode(LEAD_DEV_REVIEW_TOML.replace(/kind = "ask"\nfor = "review"\nreturned = [^\n]*/, 'kind = "wait"\nfor = "review_decided"')));
    if (!read.ok) throw new Error(read.error.code);
    const at = (inReview: boolean) => runPhrase(read.flow, { name: 'f', sha: 'ab', stepId: 'review', loopCount: 0, state: 'waiting' }, B, { inReview });
    expect(at(true)).toMatchObject({ text: 'Waiting for your review', tone: 'needs', icon: 'ask' });
    expect(at(false).tone).toBe('plain');
  });
  it('says who has the task only once it is given, and the plan limit a give waits for (t-15884)', () => {
    const now = 1_800_000_000_000;
    const limit = { wait: { window: 'five_hour', resetsAtMs: now + 80 * 60_000 }, now };
    const at = (state: 'running' | 'waiting') => runPhrase(F, { name: F.name, sha: 'ab', stepId: 'give-developer', loopCount: 0, state }, B, { limit });
    expect(at('running').text).toBe('With Developer');
    expect(at('waiting')).toMatchObject({ text: 'Plan limit, resets in 1 h 20 min', tone: 'plain' });
    expect(at('waiting').title).toMatch(/Developer: five-hour plan limit reached\. It resets in 1 h 20 min \(.+\); the flow goes on then\./);
  });
  it('says that the machines of the part refuse a give, before the plan limit it also waits for (t-17060)', () => {
    const now = 1_800_000_000_000;
    const seen = { limit: { wait: { window: 'five_hour', resetsAtMs: now + 60_000 }, now }, distrust: { count: 1, machines: 'Laptop' } };
    const at = (state: 'running' | 'waiting', stepId = 'give-developer') => runPhrase(F, { name: F.name, sha: 'ab', stepId, loopCount: 0, state }, B, seen);
    expect(at('waiting')).toMatchObject({ text: 'Laptop doesn’t trust the signing device', tone: 'plain', icon: 'wait' });
    expect(at('waiting').title).toContain('step 2: Give it to Developer\nLaptop doesn’t trust the device this flow was signed on');
    expect(at('running').text).toBe('With Developer');
  });
  it('names the part that has the task, a running check and a wait for the person', () => {
    expect(run('give-developer')).toMatchObject({ text: 'Waiting for Developer', tone: 'plain' });
    expect(run('wait-reviewer')).toMatchObject({ text: 'With Reviewer', icon: 'wait' });
    expect(run('tests', { state: 'running' })).toMatchObject({ text: 'Checking: cargo test', tone: 'working' });
    expect(run('review')).toMatchObject({ text: 'Waiting for your review', tone: 'needs' });
    expect(run('give-developer').title).toBe('Flow lead-dev-review, step 2: Give it to Developer');
  });
  it('says a paused run, and a run that ended after going back', () => {
    expect(run('tests', { state: 'paused' }).text).toBe('The flow is paused');
    expect(run('tests-passed', { state: 'ended', loopCount: 3 }).text).toBe('Went back 3 times; the flow stopped for it');
    expect(runPhrase(undefined, { name: 'old', sha: 'cd', stepId: 'x', loopCount: 0, state: 'waiting' })).toMatchObject({ text: 'In the flow old', title: 'Flow old' });
  });
});

describe('flows that could take the same card (ADR-0169 Amendment D, t-11088 c3; as agora_core::flow::overlap)', () => {
  const takes = (name: string, list: [('todo' | 'blocked'), string | undefined][]): Flow => ({ name, slots: [],
    steps: list.map(([column, label], i) => ({ id: `take-${i}`, kind: 'take' as const, column, ...(label ? { label } : {}), next: { to: 0 } })) });
  const bug = takes('bugs', [['todo', 'bug']]);
  const any = takes('any', [['todo', undefined]]);
  const feature = takes('features', [['todo', 'feature']]);
  const blockedBug = takes('unblock', [['blocked', 'bug']]);
  const late = takes('late', [['blocked', 'x'], ['todo', 'bug']]);
  const clash = (next: Flow, other: Flow) => flowOverlap(next, [{ name: other.name, flow: other }]);

  it('names the first take step that clashes and the flow it clashes with, as the writer does', () => {
    expect(clash(bug, bug)).toEqual({ flow: 'bugs', step: 'take-0' });
    expect(clash(bug, any)).toBeDefined();
    expect(clash(any, bug)).toBeDefined();
    expect(clash(any, any)).toBeDefined();
    expect(clash(bug, feature)).toBeUndefined();
    expect(clash(bug, blockedBug)).toBeUndefined();
    expect(clash(late, bug)).toEqual({ flow: 'bugs', step: 'take-1' });
    expect(clash(bug, late)).toEqual({ flow: 'late', step: 'take-0' });
    expect(flowOverlap(any, [{ name: 'features', flow: feature }, { name: 'bugs', flow: bug }])).toEqual({ flow: 'features', step: 'take-0' });
    expect(flowOverlap(bug, [{ name: 'features', flow: feature }, { name: 'unblock', flow: blockedBug }])).toBeUndefined();
    expect(flowOverlap(bug, [])).toBeUndefined();
    // As the board reads labels: without case or outer spaces.
    const shouted: Flow = { ...bug, name: 'shouted', steps: bug.steps.map((s) => (s.kind === 'take' ? { ...s, label: ' BUG ' } : s)) };
    expect(clash(bug, shouted)).toEqual({ flow: 'shouted', step: 'take-0' });
  });
});
