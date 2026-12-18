// @vitest-environment jsdom
// t-5391 (UI round 9, C; docs/reviews/2026-12-09-ui-round9-finish.md, finding 3): a request is said once. Home's request card says what
// the agent asks, so the agent's tile shows only its state; a tile whose request no card on the page shows (it waits under "N more")
// keeps its ask. The side panel's card is two lines: the agent's name, then what it wants, its machine and the time, each one line; the
// command stays whole under them, as Allow is beside it.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import { attentionList, collapseAttention, SAME_ASK_MIN } from '../net/fleet';
import type { ApprovalModel, MachineModel } from '../net/view';
import { ApprovalCard } from './ApprovalCard';
import { askWants } from './ApprovalRequest';
import { ATTENTION_SHOWN, cardedAgents, FleetConsole, shownRows } from './FleetConsole';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const NOW = Date.now();
const agent = (id: string, over: Partial<AgentTileModel> = {}): AgentTileModel =>
  ({ id: `n1/${id}`, name: `claude · ${id}`, accent: 'var(--agent-teal)', kind: 'claude', machine: 'Laptop', machineId: 'n1', workspace: '/w/webshop', project: 'webshop', projectId: 'id:webshop', state: 'needs-you', preview: '', ...over });
const ask = (id: string, agentId: string, over: Partial<ApprovalModel> = {}): ApprovalModel =>
  ({ id, node: 'n1', localId: id, agentId, agentName: '', machineName: 'Laptop', action: 'run_command', detail: `npm test ${id}`, expiresAtMs: 0, ...over }) as ApprovalModel;
const machines = [{ id: 'n1', name: 'Laptop', os: 'linux', online: true, agentsRunning: 3, lastSeenMs: NOW }] as MachineModel[];

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); localStorage.clear(); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const tileOf = (name: string) => [...host.querySelectorAll<HTMLElement>('.fleet-grid .tile')].find((t) => t.querySelector('.tile__name')?.textContent?.startsWith(name));
const tileLine = (name: string) => tileOf(name)?.querySelector('.tile__line, .tile__activity')?.textContent ?? '';

describe('the rows the queue shows now', () => {
  const rows = Array.from({ length: ATTENTION_SHOWN + 3 }, (_, i) => i);
  it('is the first only on the shell\'s Home, the first few elsewhere, and all once opened', () => {
    expect(shownRows(rows, true, false)).toEqual([0]);
    expect(shownRows(rows, true, true)).toEqual([0]);
    expect(shownRows(rows, false, false)).toEqual(rows.slice(0, ATTENTION_SHOWN));
    expect(shownRows(rows, false, true)).toEqual(rows);
    expect(shownRows([], true, false)).toEqual([]);
  });

  it('names the agents whose request a card says, one card each or one for several with the same ask', () => {
    const a = agent('a'); const b = agent('b'); const c = agent('c', { state: 'idle' });
    const one = collapseAttention(attentionList([ask('q1', a.id)], [a, b, c]));
    expect([...cardedAgents(one)]).toEqual([a.id]);
    // Agents of one kind asking the same thing on one machine (SAME_ASK_MIN or more) are one card, which says the ask for all of them.
    const same = Array.from({ length: SAME_ASK_MIN }, (_, i) => agent(`s${i}`));
    const many = collapseAttention(attentionList(same.map((x, i) => ask(`s${i}`, x.id, { detail: 'npm test' })), same));
    expect(many.some((r) => r.kind === 'many')).toBe(true);
    expect([...cardedAgents(many)].sort()).toEqual(same.map((x) => x.id).sort());
    expect(cardedAgents([]).size).toBe(0);
  });
});

describe("Home's tiles", () => {
  // Their terminals' last line is the question they ask: a carded tile does not say it either.
  const fleet = [agent('a', { preview: '1. Yes 2. No' }), agent('b', { preview: '1. Yes 2. No' }), agent('c', { state: 'idle' })];
  const approvals = [ask('q1', fleet[0]!.id), ask('q2', fleet[1]!.id)];
  const draw = (framed: boolean) => act(() => root.render(<FleetConsole framed={framed} fleet={fleet} machines={machines} approvals={approvals} link="live" now={NOW}
    onOpen={() => {}} onResolve={() => {}} onMore={framed ? () => {} : undefined} />));

  it('the shell\'s Home: the tile under the request card says only its state; the next one, behind "1 more", keeps its ask', () => {
    draw(true);
    const queue = host.querySelectorAll('.fleet-queue > li');
    expect(queue).toHaveLength(1);
    const first = queue[0]!.textContent ?? '';
    const [shown, behind] = first.includes('npm test q1') ? ['claude · a', 'claude · b'] : ['claude · b', 'claude · a'];
    expect(tileLine(shown)).toBe('');
    expect(tileOf(shown)?.querySelector('.kit-pill, [class*="pill"]')?.textContent).toContain('Needs you');
    expect(tileLine(behind)).toContain('npm test');
    // The page says each ask once.
    expect(host.textContent?.split('npm test q1').length).toBe(2);
    expect(host.textContent?.split('npm test q2').length).toBe(2);
  });

  it('the old frame\'s Home: every request has its card, so no tile repeats one', () => {
    draw(false);
    expect(host.querySelectorAll('.fleet-queue > li')).toHaveLength(2);
    expect(tileLine('claude · a')).not.toContain('npm test');
    expect(tileLine('claude · b')).not.toContain('npm test');
  });
});

describe("the side panel's card", () => {
  const a = agent('a', { name: 'fake-asks · mint' });
  const x = ask('q1', a.id, { detail: 'ls', expiresAtMs: NOW + 10 * 60_000 });

  it('is the agent on one line and what it wants, where and the time left on the next; the command stays under them', () => {
    act(() => root.render(<ApprovalCard approval={x} agent={a} onResolve={() => true} onOpen={() => {}} twoLines />));
    const card = host.querySelector('.approval-req') as HTMLElement;
    expect(card.classList.contains('approval-req--split')).toBe(true);
    const title = card.querySelector('.approval-req__ask') as HTMLElement;
    expect(title.querySelector('[aria-hidden]')?.textContent).toBe('fake-asks · mint');
    // Read aloud, the title is still the whole ask.
    expect(title.querySelector('.sr-only')?.textContent).toBe('fake-asks · mint wants to run a command');
    expect(card.querySelector('.approval-req__where')).toBeNull();
    const wants = card.querySelector('.approval-req__wants') as HTMLElement;
    // The time before the machine: a narrow card cuts the machine's name, never the time left.
    // The separators hold a no-break space: a plain one at the start of a flex item is dropped ("8 min ago· Laptop").
    expect(wants.textContent?.replace(/\u00a0/g, ' ')).toMatch(/^Wants to run a command · \d+ min left · Laptop$/);
    expect(wants.textContent).toContain('\u00a0· ');
    expect(wants.title).toBe(wants.textContent?.replace(/\u00a0/g, ' '));
    expect(card.querySelector('.approval-req__cmd')?.textContent).toBe('run_command · ls');
  });

  it('lets the time and the machine go under the ask as one wrapped line, each behind a separator a line start hides (t-10478)', () => {
    act(() => root.render(<ApprovalCard approval={x} agent={a} onResolve={() => true} onOpen={() => {}} twoLines />));
    const line = host.querySelector('.approval-req__wants > .approval-req__wants-line') as HTMLElement;
    expect([...line.children].map((c) => c.className.split(' ').pop())).toEqual(['approval-req__wants-what', 'approval-req__wants-when', 'approval-req__wants-machine']);
    // The ask holds no separator; the time and the machine each start with one, in a span of its own the line's clip can hide.
    expect(line.querySelector('.approval-req__wants-what .approval-req__wants-sep')).toBeNull();
    expect(line.querySelector('.approval-req__wants-when > .approval-req__wants-sep:first-child')?.textContent).toBe('\u00a0· ');
    expect(line.querySelector('.approval-req__wants-machine > .approval-req__wants-sep:first-child')?.textContent).toBe('\u00a0· ');
  });

  it('keeps the whole ask in its title where the card is not the side panel\'s (the Office ask, the galleries)', () => {
    act(() => root.render(<ApprovalCard approval={x} agent={a} onResolve={() => true} />));
    const card = host.querySelector('.approval-req') as HTMLElement;
    expect(card.classList.contains('approval-req--split')).toBe(false);
    expect(card.querySelector('.approval-req__ask')?.textContent).toBe('fake-asks · mint wants to run a command');
    expect(card.querySelector('.approval-req__wants')).toBeNull();
    expect(card.querySelector('.approval-req__cmd')?.textContent).toBe('run_command · ls');
  });

  it('draws its last minute in the needs colour, as every request\'s time', () => {
    act(() => root.render(<ApprovalCard approval={{ ...x, expiresAtMs: NOW + 30_000 }} agent={a} onResolve={() => true} twoLines />));
    expect(host.querySelector('.approval-req__wants [data-ask-left="last"]')?.className).toContain('text-needs-you');
  });

  it('says how long ago it asked when the request has no end (short: the line already says it asks), and asks permission for an action it does not know', () => {
    const y = ask('q2', a.id, { action: 'frobnicate', detail: '', requestedAtMs: NOW - 3 * 60_000 });
    expect(askWants(y)).toBe('Asks permission');
    act(() => root.render(<ApprovalCard approval={y} agent={a} onResolve={() => true} twoLines />));
    expect(host.querySelector('.approval-req__wants')?.textContent?.replace(/\u00a0/g, ' ')).toMatch(/^Asks permission · 3 min ago · Laptop$/);
  });
});
