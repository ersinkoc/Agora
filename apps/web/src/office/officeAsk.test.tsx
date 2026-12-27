// @vitest-environment jsdom
import { act, useState } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import { useAnswerGuard } from '../components/useAnswerGuard';
import { ATTENTION_DWELL_MS, attentionPrefs } from '../net/attention';
import type { ApprovalModel } from '../net/view';
import { CampusOverview } from './CampusOverview';
import { isDismissedUnknown, useSkipMemory } from '../net/skipApproval';
import { askWaited, firstAskedAt, inAttentionOrder, needsWaited, OfficeAsk, withChanges, officeAskLayout, requestsByAgent } from './OfficeAsk';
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
function Campus({ needsYou, asks, inSidebar }: { needsYou: Overview['needsYou']; asks: ReadonlyMap<string, ApprovalModel>; inSidebar?: () => void }) {
  const [answering, setAnswering] = useState<string>();
  return <CampusOverview overview={overview(needsYou)} projects={[]} changes={[]} names={new Map()} locations={new Map()} now={0}
    ask={(id) => { const x = asks.get(id); return x ? <OfficeAsk approval={x} agent={agent} onResolve={() => true} /> : undefined; }}
    answering={answering} onAnswering={setAnswering} {...(inSidebar ? { inSidebar } : {})} onProject={() => {}} onVisit={() => {}} onBoard={() => {}} />;
}

// t-4478 (R6-4, the round 5 close audit's gap 4): since t-4267 one request is never drawn twice. While the shell's right sidebar draws
// the requests, the campus column's "Needs you" is one line saying how many wait there, which opens it; no rows, no Answer, no card.
describe('Campus "Needs you" beside an open sidebar', () => {
  it('is one line that opens the sidebar, and the rows come back when the sidebar closes', () => {
    const one = ask();
    const two = ask({ id: 'n1/p2', localId: 'p2', agentId: 'n1/a2', agentName: 'claude · plum' });
    const asks = new Map([[one.agentId, one], [two.agentId, two]]);
    const rows = [row('n1/a1', 'codex · mint'), row('n1/a2', 'claude · plum')];
    const opened: string[] = [];
    act(() => root.render(<Campus needsYou={rows} asks={asks} inSidebar={() => opened.push('needs')} />));
    expect(host.querySelector('[data-office-answer]')).toBeNull();
    expect(host.querySelector('.office-needs-row')).toBeNull();
    const line = host.querySelector('[data-office-needs-sidebar] button') as HTMLButtonElement;
    // t-5495/t-5498 polish: it names who waits.
    expect(line.textContent).toBe('2 agents wait: codex · mint, claude · plum');
    expect([...line.querySelectorAll('.office-needs-name')].map((name) => name.textContent)).toEqual(['codex · mint', 'claude · plum']);
    act(() => line.click());
    expect(opened).toEqual(['needs']);
    act(() => root.render(<Campus needsYou={rows} asks={asks} />));
    expect(host.querySelector('[data-office-needs-sidebar]')).toBeNull();
    expect(host.querySelectorAll('[data-office-answer]').length).toBe(2);
  });

  it('names the one agent that waits and what it asks, and past three names says how many more', () => {
    const asks = new Map([[ask().agentId, ask()]]);
    const opened: string[] = [];
    const words = (id: string) => (id === 'n1/a1' ? { words: 'wants to run a command' } : undefined);
    act(() => root.render(<CampusOverview overview={overview([row('n1/a1', 'codex · mint')])} projects={[]} changes={[]} names={new Map()}
      locations={new Map()} now={0} ask={(id) => (asks.has(id) ? <span /> : undefined)} asks={words} inSidebar={() => opened.push('needs')}
      onProject={() => {}} onVisit={() => {}} onBoard={() => {}} />));
    const line = host.querySelector('[data-office-needs-sidebar] button') as HTMLButtonElement;
    expect(line.textContent).toBe('codex · mintwants to run a command');
    expect(line.querySelector('small')?.textContent).toBe('wants to run a command');
    expect(line.title).toBe('Open Needs you in the sidebar');
    act(() => line.click());
    expect(opened).toEqual(['needs']);
    const five = ['mint', 'plum', 'teal', 'amber', 'sky'].map((name, i) => row(`n1/a${i}`, `claude · ${name}`));
    act(() => root.render(<Campus needsYou={five} asks={asks} inSidebar={() => {}} />));
    expect((host.querySelector('[data-office-needs-sidebar] button') as HTMLButtonElement).textContent)
      .toBe('5 agents wait: claude · mint, claude · plum, claude · teal and 2 more');
    // The mark where the names go never reaches the page.
    expect(host.textContent).not.toContain('\ue000');
  });

  it('closes a card that was open when the sidebar opens', () => {
    const one = ask();
    const asks = new Map([[one.agentId, one]]);
    act(() => root.render(<Campus needsYou={[row('n1/a1', 'codex · mint')]} asks={asks} />));
    act(() => host.querySelector<HTMLButtonElement>('[data-office-answer]')!.click());
    expect(host.querySelector('[data-office-ask]')).not.toBeNull();
    act(() => root.render(<Campus needsYou={[row('n1/a1', 'codex · mint')]} asks={asks} inSidebar={() => {}} />));
    expect(host.querySelector('[data-office-ask]')).toBeNull();
    act(() => root.render(<Campus needsYou={[row('n1/a1', 'codex · mint')]} asks={asks} />));
    // Closed for good: it does not open again by itself when the sidebar closes.
    expect(host.querySelector('[data-office-ask]')).toBeNull();
  });
});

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

  // The Office on a phone (option (b)): Answer opens the agent's own screen, which answers; no card opens here, and nothing is signed.
  it('on a phone hand the answer to the agent\'s screen: no card opens and no answer is sent from here', () => {
    const one = ask();
    const handed: string[] = [];
    let resolved = 0;
    act(() => root.render(<CampusOverview overview={overview([row('n1/a1', 'codex · mint')])} projects={[]} changes={[]} names={new Map()}
      locations={new Map()} now={0} ask={(id) => (id === one.agentId ? <OfficeAsk approval={one} agent={agent} onResolve={() => { resolved++; return true; }} /> : undefined)}
      onAnswering={() => { throw new Error('no card opens on a phone'); }} onHandOff={(id) => handed.push(id)} onProject={() => {}} onVisit={() => {}} onBoard={() => {}} />));
    const answer = host.querySelector<HTMLButtonElement>('[data-office-answer]')!;
    expect(answer.textContent).toBe('Answer');
    expect(answer.getAttribute('aria-label')).toBe("Answer codex · mint's request");
    expect(answer.hasAttribute('aria-expanded')).toBe(false);
    act(() => answer.click());
    expect(handed).toEqual(['n1/a1']);
    expect(host.querySelector('[data-office-ask]')).toBeNull();
    expect(resolved).toBe(0);
  });

  // Office round 5: a row says what its agent asks before where it is, so the person can tell the requests apart before opening one.
  it('say what each agent asks on its row, and only where it is and how long it has waited when it holds no request', () => {
    const one = ask();
    act(() => root.render(<CampusOverview overview={overview([row('n1/a1', 'codex · mint'), row('n1/a2', 'claude · plum')])} projects={[]}
      changes={[]} names={new Map()} locations={new Map()} now={0} ask={(id) => (id === one.agentId ? <OfficeAsk approval={one} agent={agent} /> : undefined)}
      asks={(id) => (id === one.agentId ? { words: 'wants to run a command', waited: '3 min' } : { waited: '5 min' })} onProject={() => {}} onVisit={() => {}} onBoard={() => {}} />));
    const rows = [...host.querySelectorAll('.office-needs-row')].map((item) => [...item.querySelectorAll('small')].map((small) => small.textContent));
    // An agent that waits in its terminal with no request the window holds says how long, without words.
    expect(rows).toEqual([['wants to run a command', 'laptop · proj· 3 min'], ['laptop · proj· 5 min']]);
    // The place shortens first; the wait is its own part that does not.
    expect(host.querySelector('.office-needs-place .office-needs-waited')?.textContent).toBe('· 3 min');
  });

  it('offer no Answer for a row whose agent has no pending request the window holds', () => {
    draw([row('n1/a1', 'codex · mint')], new Map());
    expect(host.querySelector('[data-office-answer]')).toBeNull();
  });
});

// t-3012: every request an agent waits on is its own card, and an unknown-shape switch dismissed here leaves nothing behind.
describe('the requests the Office shows', () => {
  it('keeps every request of an agent, in the order the window holds them, and drops only an unknown switch dismissed here', () => {
    const one = ask();
    const two = ask({ id: 'n1/p2', localId: 'p2' });
    const other = ask({ id: 'n1/p3', localId: 'p3', agentId: 'n1/a2' });
    const unknown = ask({ id: 'n1/p4', localId: 'p4', agentId: 'n1/a2', skipUnknown: true });
    const gone = ask({ id: 'n1/p5', localId: 'p5', agentId: 'n1/a3', skipUnknown: true });
    const dismissed = (id: string) => id === 'n1/p5' || id === 'n1/p1';
    const by = requestsByAgent([one, other, two, unknown, gone], dismissed);
    // n1/p1 is no unknown switch: a dismissal of its id means nothing.
    expect([...by.entries()].map(([id, list]) => [id, list.map((x) => x.id)])).toEqual([
      ['n1/a1', ['n1/p1', 'n1/p2']], ['n1/a2', ['n1/p3', 'n1/p4']],
    ]);
  });

  // The Office as it keeps its requests: grouped, less the dismissed unknown ones, redrawn when one is dismissed.
  function Live({ approvals }: { approvals: ApprovalModel[] }) {
    useSkipMemory();
    const asking = requestsByAgent(approvals, isDismissedUnknown);
    const [answering, setAnswering] = useState<string>();
    const rows = [...new Set(approvals.map((x) => x.agentId))].map((id) => row(id, id));
    return <CampusOverview overview={overview(rows)} projects={[]} changes={[]} names={new Map()} locations={new Map()} now={0}
      ask={(id) => { const list = asking.get(id); return list ? <>{list.map((x) => <OfficeAsk key={x.id} approval={x} agent={agent} onResolve={() => true} />)}</> : undefined; }}
      answering={answering} onAnswering={setAnswering} onProject={() => {}} onVisit={() => {}} onBoard={() => {}} />;
  }

  // T44 with two cards of one agent: under the Office's one guard (keyed as Office.tsx keys it), the card that moves up when the one above
  // it was answered or dismissed takes no answer before a fresh dwell.
  function Shared({ approvals, onResolve }: { approvals: ApprovalModel[]; onResolve: () => boolean }) {
    useSkipMemory();
    const asking = requestsByAgent(approvals, isDismissedUnknown);
    const list = asking.get('n9/a1') ?? [];
    const guard = useAnswerGuard(approvals.map((x) => x.id), (status) => officeAskLayout({
      whole: false, pane: 'agent', closeUp: list.map((x) => x.id).join(' '), rows: [], recalls: [], route: false, unavailable: false,
      requests: [...asking.values()].flat().map((x) => [x.id, status(x.id)]),
    }), false);
    return <>{list.map((x) => <OfficeAsk key={x.id} approval={x} agent={agent} guard={guard} onResolve={onResolve} />)}</>;
  }
  const allows = () => buttons().filter((b) => b.textContent === 'Allow');

  it('wait a fresh dwell on the card that moved up after the one above it was answered', async () => {
    vi.useFakeTimers();
    const one = ask({ id: 'n9/p1', node: 'n9', agentId: 'n9/a1' });
    const two = ask({ id: 'n9/p2', node: 'n9', localId: 'p2', agentId: 'n9/a1', detail: 'cargo build' });
    const onResolve = vi.fn(() => true);
    act(() => root.render(<Shared approvals={[one, two]} onResolve={onResolve} />));
    expect(host.querySelectorAll('[data-office-ask]')).toHaveLength(2);
    await wait(ATTENTION_DWELL_MS + 10);
    act(() => allows()[0]!.click());
    expect(onResolve).toHaveBeenCalledTimes(1);
    // Answered: its card goes, the second takes its place under the pointer.
    act(() => root.render(<Shared approvals={[two]} onResolve={onResolve} />));
    expect([...host.querySelectorAll('[data-office-ask]')].map((x) => x.getAttribute('data-office-ask'))).toEqual(['n9/p2']);
    act(() => allows()[0]!.click());
    expect(onResolve).toHaveBeenCalledTimes(1);
    await wait(ATTENTION_DWELL_MS + 10);
    act(() => allows()[0]!.click());
    expect(onResolve).toHaveBeenCalledTimes(2);
  });

  it('wait a fresh dwell on the card that moved up after an unknown switch above it was dismissed', async () => {
    vi.useFakeTimers();
    const unknown = ask({ id: 'n9/p3', node: 'n9', localId: 'p3', agentId: 'n9/a1', action: 'agent.skip_permissions', skipUnknown: true });
    const plain = ask({ id: 'n9/p4', node: 'n9', localId: 'p4', agentId: 'n9/a1' });
    const onResolve = vi.fn(() => true);
    act(() => root.render(<Shared approvals={[unknown, plain]} onResolve={onResolve} />));
    await wait(ATTENTION_DWELL_MS + 10);
    act(() => button('Dismiss')!.click());
    expect([...host.querySelectorAll('[data-office-ask]')].map((x) => x.getAttribute('data-office-ask'))).toEqual(['n9/p4']);
    act(() => allows()[0]!.click());
    expect(onResolve).not.toHaveBeenCalled();
    await wait(ATTENTION_DWELL_MS + 10);
    act(() => allows()[0]!.click());
    expect(onResolve).toHaveBeenCalledTimes(1);
  });

  it('opens both cards of an agent with two pending requests', () => {
    const one = ask({ id: 'n7/p1', node: 'n7', agentId: 'n7/a1' });
    const two = ask({ id: 'n7/p2', node: 'n7', localId: 'p2', agentId: 'n7/a1', detail: 'cargo build' });
    act(() => root.render(<Live approvals={[one, two]} />));
    expect(host.querySelectorAll('[data-office-answer]')).toHaveLength(1);
    act(() => host.querySelector<HTMLButtonElement>('[data-office-answer]')!.click());
    expect([...host.querySelectorAll('[data-office-ask]')].map((x) => x.getAttribute('data-office-ask'))).toEqual(['n7/p1', 'n7/p2']);
    expect(host.textContent).toContain('cargo test -p agora-hub');
    expect(host.textContent).toContain('cargo build');
  });

  it('leaves no Answer behind once an unknown switch is dismissed, and keeps the agent\'s other request', () => {
    const unknown = ask({ id: 'n8/p1', node: 'n8', agentId: 'n8/a1', action: 'skip_permissions', skipUnknown: true });
    act(() => root.render(<Live approvals={[unknown]} />));
    act(() => host.querySelector<HTMLButtonElement>('[data-office-answer]')!.click());
    expect(host.textContent).toContain('A request this window does not understand');
    act(() => button('Dismiss')!.click());
    expect(host.querySelector('[data-office-answer]')).toBeNull();
    expect(host.querySelector('[data-office-ask]')).toBeNull();
    // An agent with a dismissed unknown switch and a plain request keeps its Answer, for the plain one.
    const plain = ask({ id: 'n8/p2', node: 'n8', localId: 'p2', agentId: 'n8/a1' });
    act(() => root.render(<Live approvals={[unknown, plain]} />));
    act(() => host.querySelector<HTMLButtonElement>('[data-office-answer]')!.click());
    expect([...host.querySelectorAll('[data-office-ask]')].map((x) => x.getAttribute('data-office-ask'))).toEqual(['n8/p2']);
  });
});

// Audit round 3 Gap 11: Campus leads with who needs you and what changed; its counts are one line; the GitHub row comes last.
describe('the Campus pane', () => {
  it('reads Needs you, Just now, Project work, then the routes and the footer, under one line of counts', () => {
    const counts = { ...overview([row('n1/a1', 'codex · mint')]), online: 3, machines: 4, working: 2, idle: 1 } as Overview;
    const change = { key: 'state:n1/a2:idle:1', kind: 'state' as const, atMs: 1, agentId: 'n1/a2', state: 'idle' as const };
    act(() => root.render(<CampusOverview overview={counts} projects={[]} changes={[change]} names={new Map([['n1/a2', 'claude · plum']])}
      locations={new Map()} now={1} footer={<p data-footer="">GitHub</p>} onProject={() => {}} onVisit={() => {}} onBoard={() => {}} />));
    expect([...host.querySelectorAll('h3')].map((h) => h.textContent)).toEqual(['Needs you (1)', 'Just now', 'Project work', 'Between buildings']);
    expect(host.querySelector('.office-campus-summary')?.textContent).toBe('3 of 4 buildings online2 working1 idle');
    expect(host.querySelector('.office-overview')?.lastElementChild?.hasAttribute('data-footer')).toBe(true);
    // All online: the count alone.
    act(() => root.render(<CampusOverview overview={{ ...counts, online: 4 } as Overview} projects={[]} changes={[]} names={new Map()}
      locations={new Map()} now={1} onProject={() => {}} onVisit={() => {}} onBoard={() => {}} />));
    expect(host.querySelector('.office-campus-summary')?.textContent).toBe('4 buildings online2 working1 idle');
  });
});

describe('work that stopped, on Campus (audit round 4 Gap 17)', () => {
  it('lists a stalled agent after Needs you, with its task, its place and for how long it has been idle, and opens it', () => {
    const now = 20 * 60_000;
    const location = { machine: 'n1', floor: 'project:p', agent: 'n1/a2' };
    const stuck = { ...overview([row('n1/a1', 'codex · mint')]),
      stalled: [{ location, name: 'board-keeper · slate', machine: 'laptop', floor: 'proj', task: 'Add the usage chart' }] } as Overview;
    const onVisit = vi.fn();
    act(() => root.render(<CampusOverview overview={stuck} projects={[]} changes={[]} names={new Map()} locations={new Map()} now={now}
      sinceOf={(id) => (id === 'n1/a2' ? now - 12 * 60_000 : undefined)} onProject={() => {}} onVisit={onVisit} onBoard={() => {}} />));
    expect([...host.querySelectorAll('h3')].map((h) => h.textContent).slice(0, 2)).toEqual(['Needs you (1)', 'Stalled']);
    const stalledRow = host.querySelector('.office-stalled .office-row') as HTMLButtonElement;
    expect(stalledRow.textContent).toBe('board-keeper · slateAdd the usage chart · laptop · proj · idle 12 min');
    act(() => stalledRow.click());
    expect(onVisit).toHaveBeenCalledWith(location);
    // Without a known time, no time; with none stalled, no section.
    act(() => root.render(<CampusOverview overview={stuck} projects={[]} changes={[]} names={new Map()} locations={new Map()} now={now}
      onProject={() => {}} onVisit={onVisit} onBoard={() => {}} />));
    expect(host.querySelector('.office-stalled .office-row small')?.textContent).toBe('Add the usage chart · laptop · proj');
    act(() => root.render(<CampusOverview overview={{ ...stuck, stalled: [] }} projects={[]} changes={[]} names={new Map()} locations={new Map()}
      now={now} onProject={() => {}} onVisit={onVisit} onBoard={() => {}} />));
    expect(host.querySelector('.office-stalled')).toBeNull();
  });
});

// Office round 5: Campus's "Needs you" in the window's order, each row with how long it has waited.
describe('the order and the wait of the "Needs you" rows', () => {
  const at = (agent: string) => ({ location: { machine: 'm', floor: 'f', agent }, name: agent });
  it('puts the rows in the window\'s attention order, an agent named twice at its first place, the rest after in their own order', () => {
    const rows = [at('a'), at('b'), at('c'), at('d')];
    expect(inAttentionOrder(rows, ['c', 'a', 'c']).map((row) => row.name)).toEqual(['c', 'a', 'b', 'd']);
    expect(inAttentionOrder(rows, []).map((row) => row.name)).toEqual(['a', 'b', 'c', 'd']);
  });
  it('adds the wait from a minute on, and nothing when the time is unknown', () => {
    const now = 10_000_000;
    expect(needsWaited(now - 30_000, now)).toBeUndefined();
    expect(needsWaited(now - 3 * 60_000, now)).toBe('3 min');
    expect(needsWaited(undefined, now)).toBeUndefined();
  });
  it('takes the first request\'s own time, and none when no request has one', () => {
    expect(firstAskedAt([{ requestedAtMs: 0 }, { requestedAtMs: 5_000 }, { requestedAtMs: 3_000 }])).toBe(3_000);
    expect(firstAskedAt([{}, { requestedAtMs: 0 }])).toBeUndefined();
  });
});

describe('the close-up says how long a request has waited', () => {
  it('says "Asked just now" for the first minute, then the wait, and nothing when it is not known', () => {
    const now = 10 * 60_000;
    expect(askWaited(now - 5_000, now)).toBe('Asked just now');
    expect(askWaited(now + 5_000, now)).toBe('Asked just now');
    expect(askWaited(now - 3 * 60_000, now)).toBe('Waiting 3 min');
    expect(askWaited(undefined, now)).toBeUndefined();
    expect(askWaited(0, now)).toBeUndefined();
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

describe('what the work changed, on a desk tag and a Places row (audit round 4 Gap 16)', () => {
  it('ends the line in the workspace\'s changed files, stands alone without a line, and adds nothing at 0', () => {
    expect(withChanges('Add the usage chart', 3)).toBe('Add the usage chart · 3 files');
    expect(withChanges(undefined, 1)).toBe('1 file');
    expect(withChanges('on a break in the garden', 0)).toBe('on a break in the garden');
    expect(withChanges(undefined)).toBeUndefined();
    setLanguage('tr');
    expect(withChanges('Grafiği ekle', 2)).toBe('Grafiği ekle · 2 dosya');
  });
});
