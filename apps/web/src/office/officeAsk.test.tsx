// @vitest-environment jsdom
import { act, useState } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import { useAnswerGuard } from '../components/useAnswerGuard';
import { ATTENTION_DWELL_MS, attentionPrefs } from '../net/attention';
import type { ApprovalModel } from '../net/view';
import { CampusOverview } from './CampusOverview';
import { OfficeAsk, officeAskLayout } from './OfficeAsk';
import type { campusOverview } from './overview';

// t-2950 (Office round 2, gap 6): a request is answered in the Office with the window's own card, through the panels' own resolve.

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => {
  setLanguage('en');
  localStorage.clear();
  attentionPrefs.reset();
  vi.spyOn(document, 'hasFocus').mockImplementation(() => true);
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  document.body.replaceChildren();
  vi.useRealTimers();
  vi.restoreAllMocks();
});

const ask = (over: Partial<ApprovalModel> = {}): ApprovalModel =>
  ({ id: 'n1/p1', node: 'n1', localId: 'p1', agentId: 'n1/a1', agentName: 'codex · mint', machineName: 'laptop', action: 'run_command',
    detail: 'cargo test -p agora-hub', expiresAtMs: 0, ...over });
const agent = { accent: 'var(--agent-mint)', kind: 'codex', name: 'codex · mint' };
const buttons = (within: ParentNode = document) => [...within.querySelectorAll('button')];
const button = (text: string, within: ParentNode = document) => buttons(within).find((b) => b.textContent === text) as HTMLButtonElement | undefined;
const wait = (ms: number) => act(async () => { await vi.advanceTimersByTimeAsync(ms); });

describe('a request answered in the Office', () => {
  it('is the side panel\'s card: the ask whole, the dwell before Allow, and one answer through the same resolve with the same request', async () => {
    vi.useFakeTimers();
    const x = ask();
    const onResolve = vi.fn(() => true);
    act(() => root.render(<OfficeAsk approval={x} agent={agent} onResolve={onResolve} />));
    const card = host.querySelector('[data-office-ask] [data-density="card"]')!;
    expect(card.textContent).toContain('codex · mint wants to run a command');
    expect(card.querySelector('.approval-req__cmd')?.textContent).toBe('run_command · cargo test -p agora-hub');
    expect(buttons(card).map((b) => b.textContent)).toEqual(['Deny', 'Allow']);
    act(() => button('Allow', card)!.click());
    expect(onResolve).not.toHaveBeenCalled();
    await wait(ATTENTION_DWELL_MS + 10);
    act(() => button('Allow', card)!.click());
    act(() => button('Allow', card)?.click());
    expect(onResolve).toHaveBeenCalledTimes(1);
    expect(onResolve).toHaveBeenCalledWith(x, true, undefined, undefined);
    expect((onResolve.mock.calls[0] as unknown[])[0]).toBe(x);
  });

  it('says no on Deny, with the same request', async () => {
    vi.useFakeTimers();
    const x = ask();
    const onResolve = vi.fn(() => true);
    act(() => root.render(<OfficeAsk approval={x} agent={agent} onResolve={onResolve} />));
    await wait(ATTENTION_DWELL_MS + 10);
    act(() => button('Deny')!.click());
    expect(onResolve).toHaveBeenCalledWith(x, false, undefined, undefined);
  });

  // Review of t-2950 (T44): the Office's guard answers nothing while the link is down, and the dwell starts again when it comes back.
  it('answers nothing while the link is down, and waits again after it came back', async () => {
    vi.useFakeTimers();
    const x = ask();
    const onResolve = vi.fn(() => true);
    function Guarded({ stale }: { stale: boolean }) {
      const guard = useAnswerGuard([x.id], () => x.id, stale);
      return <OfficeAsk approval={x} agent={agent} guard={guard} onResolve={onResolve} />;
    }
    act(() => root.render(<Guarded stale />));
    await wait(ATTENTION_DWELL_MS + 10);
    expect(host.textContent).toContain('connection');
    act(() => button('Allow')!.click());
    expect(onResolve).not.toHaveBeenCalled();
    act(() => root.render(<Guarded stale={false} />));
    act(() => button('Allow')!.click());
    expect(onResolve).not.toHaveBeenCalled();
    await wait(ATTENTION_DWELL_MS + 10);
    act(() => button('Allow')!.click());
    expect(onResolve).toHaveBeenCalledWith(x, true, undefined, undefined);
  });

  it('is read-only in a window that cannot answer (a viewer): the ask, no answers', () => {
    act(() => root.render(<OfficeAsk approval={ask()} agent={agent} />));
    expect(host.textContent).toContain('cargo test -p agora-hub');
    expect(button('Allow')).toBeUndefined();
    expect(button('Deny')).toBeUndefined();
  });
});

type Overview = ReturnType<typeof campusOverview>;
const row = (id: string, name: string) => ({ location: { machine: 'laptop', floor: 'proj', agent: id }, name, machine: 'laptop', floor: 'proj' });
const overview = (needsYou: Overview['needsYou']): Overview => ({
  online: 1, machines: 1, working: 0, idle: 0, needsYou, attentionByMachine: new Map(), tasks: { open: 0, claimed: 0, review: 0 }, work: [], connections: [],
} as unknown as Overview);

// The Office keeps which request is open (its answer guard follows it); this host keeps it the same way.
function Campus({ needsYou, asks }: { needsYou: Overview['needsYou']; asks: ReadonlyMap<string, ApprovalModel> }) {
  const [answering, setAnswering] = useState<string>();
  return <CampusOverview overview={overview(needsYou)} projects={[]} changes={[]} names={new Map()} locations={new Map()} now={0}
    ask={(id) => { const x = asks.get(id); return x ? <OfficeAsk approval={x} agent={agent} onResolve={() => true} /> : undefined; }}
    answering={answering} onAnswering={setAnswering} onProject={() => {}} onVisit={() => {}} onBoard={() => {}} />;
}

describe('Campus "Needs you" rows', () => {
  const draw = (needsYou: Overview['needsYou'], asks: ReadonlyMap<string, ApprovalModel>) =>
    act(() => root.render(<Campus needsYou={needsYou} asks={new Map(asks)} />));

  it('open a request\'s card in place, and after it is answered the focus goes to the next row, then to the overview', () => {
    const one = ask();
    const two = ask({ id: 'n1/p2', localId: 'p2', agentId: 'n1/a2', agentName: 'claude · plum' });
    const asks = new Map([[one.agentId, one], [two.agentId, two]]);
    draw([row('n1/a1', 'codex · mint'), row('n1/a2', 'claude · plum')], asks);
    const answers = () => [...host.querySelectorAll<HTMLButtonElement>('[data-office-answer]')];
    expect(answers().map((b) => b.getAttribute('aria-label'))).toEqual(["Answer codex · mint's request", "Answer claude · plum's request"]);
    expect(host.querySelector('[data-office-ask]')).toBeNull();
    act(() => answers()[0]!.click());
    expect(answers()[0]!.getAttribute('aria-expanded')).toBe('true');
    expect(host.querySelector('[data-office-ask]')?.getAttribute('data-office-ask')).toBe('n1/p1');
    // Answered: the agent leaves the list, and the next row's Answer takes the focus.
    asks.delete(one.agentId);
    draw([row('n1/a2', 'claude · plum')], asks);
    expect(host.querySelector('[data-office-ask]')).toBeNull();
    expect(document.activeElement).toBe(answers()[0]);
    act(() => answers()[0]!.click());
    asks.delete(two.agentId);
    draw([], asks);
    expect(host.querySelector('[data-office-answer]')).toBeNull();
    expect(document.activeElement).toBe(host.querySelector('.office-overview'));
  });

  // Review of t-2950: a request answered elsewhere while its agent still needs you closes the card and never reopens it by itself, and a
  // focus outside the list is never taken.
  it('close a card whose request went while its agent stays, open nothing by itself after, and leave a focus elsewhere alone', () => {
    const one = ask();
    const outside = document.createElement('input');
    document.body.append(outside);
    draw([row('n1/a1', 'codex · mint')], new Map([[one.agentId, one]]));
    act(() => host.querySelector<HTMLButtonElement>('[data-office-answer]')!.click());
    expect(host.querySelector('[data-office-ask]')).not.toBeNull();
    outside.focus();
    draw([row('n1/a1', 'codex · mint')], new Map());
    expect(host.querySelector('[data-office-ask]')).toBeNull();
    expect(document.activeElement).toBe(outside);
    const next = ask({ id: 'n1/p9', localId: 'p9' });
    draw([row('n1/a1', 'codex · mint')], new Map([[next.agentId, next]]));
    expect(host.querySelector('[data-office-ask]')).toBeNull();
    expect(host.querySelector('[data-office-answer]')?.getAttribute('aria-expanded')).toBe('false');
  });

  it('offer no Answer for a row whose agent has no pending request the window holds', () => {
    draw([row('n1/a1', 'codex · mint')], new Map());
    expect(host.querySelector('[data-office-answer]')).toBeNull();
  });
});

describe("the Office's answer guard key", () => {
  // Review of t-2950: everything that moves a card or changes what it says starts the dwell again.
  it('changes with each thing that moves or changes a request card', () => {
    const base = { whole: false, pane: 'campus', closeUp: undefined, answering: 'n1/a2', rows: ['n1/a1', 'n1/a2'], notice: undefined,
      recalls: [], route: false, unavailable: false, requests: [['n1/p2', 'open']] };
    const key = officeAskLayout(base);
    const moved = [
      { whole: true }, { pane: 'places' }, { closeUp: 'n1/p1' }, { answering: 'n1/a1' }, { rows: ['n1/a2'] }, { rows: ['n1/a0', 'n1/a1', 'n1/a2'] },
      { notice: 'refused' }, { recalls: [['n1/a5', 'returning', '']] }, { route: true }, { unavailable: true }, { requests: [['n1/p2', 'held']] },
    ];
    for (const change of moved) expect(officeAskLayout({ ...base, ...change }), JSON.stringify(change)).not.toBe(key);
    // A recall row that gains its task line moves the list as much as a new row.
    const walking = { ...base, recalls: [['n1/a5', 'returning', '']] };
    expect(officeAskLayout({ ...walking, recalls: [['n1/a5', 'board', 'Fix the login redirect']] })).not.toBe(officeAskLayout(walking));
    expect(officeAskLayout({ ...base })).toBe(key);
  });
});
