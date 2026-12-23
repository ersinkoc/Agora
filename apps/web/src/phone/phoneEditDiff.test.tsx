// @vitest-environment jsdom
// The phone's full request card draws an edit as its lines, as Needs you's frame does (t-4362 (a)'s follow-up): the file, how many lines
// it adds and removes, then the removed and added lines, read from the request's own input only (`editDiff`), with the input as it came
// one tap away. An input that is not one edit tool's whole shape, a cut one, or a request that is not an edit is shown as it came.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import type { ApprovalModel } from '../net/view';
import { PhoneHome } from './Phone';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
vi.mock('../terminal/TerminalView', () => ({ TerminalView: () => null }));

const agent: AgentTileModel = { id: 'n1/a', name: 'claude · teal', accent: 'var(--agent-teal)', kind: 'claude', machine: 'laptop', machineId: 'n1', workspace: 'w', project: 'login-fix', state: 'needs-you', preview: '' };
const machines = [{ id: 'n1', name: 'laptop', os: 'linux', online: true, agentsRunning: 1, lastSeenMs: 0 }];
const edit = JSON.stringify({ file_path: 'src/auth.rs', old_string: 'let token = req.header("x-token")?;', new_string: 'let token = req.cookie("session")?;' });
const ask = (over: Partial<ApprovalModel>): ApprovalModel =>
  ({ id: 'n1/p1', node: 'n1', localId: 'p1', agentId: 'n1/a', agentName: 'claude · teal', machineName: 'laptop', action: 'Edit', detail: edit, expiresAtMs: 0, ...over });

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const draw = (x: ApprovalModel) => act(() => root.render(
  <PhoneHome view="needs" agents={[agent]} machines={machines} approvals={[x]} onResolve={() => true} link="live" onOpen={() => {}} />));
const card = () => host.querySelector('.phone-req') as HTMLElement;
const buttons = () => [...card().querySelectorAll<HTMLButtonElement>('button')];
const review = () => act(() => buttons().find((b) => b.textContent === 'Review')!.click());

describe('the phone\'s request card draws an edit as its lines (t-4362 (a) follow-up)', () => {
  it('shows the file and the lines it removes and adds, from its own input, with the input as it came one tap away', () => {
    draw(ask({}));
    review();
    const diff = card().querySelector('[data-edit-diff]');
    expect(diff?.querySelector('figcaption')?.textContent).toContain('src/auth.rs');
    expect(diff?.textContent).toContain('1 line added, 1 removed');
    const lines = [...(diff?.querySelectorAll('[data-line]') ?? [])].map((l) => `${l.getAttribute('data-line')} ${l.lastElementChild?.textContent}`);
    expect(lines).toEqual(['del let token = req.header("x-token")?;', 'add let token = req.cookie("session")?;']);
    const full = card().querySelector('details');
    expect(full?.hasAttribute('open')).toBe(false);
    expect(full?.textContent).toContain('new_string');
    // The input as it came is only inside that fold.
    expect([...card().querySelectorAll('.phone-card__detail')].map((d) => d.closest('details'))).toEqual([full]);
    // Above the answers, in the card they belong to.
    const allow = [...card().querySelectorAll('button')].find((b) => b.textContent === 'Allow');
    expect(diff?.compareDocumentPosition(allow as Node)).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
  });

  it('shows the input as it came for a shape it does not know, a cut input, or a request that is not an edit', () => {
    for (const x of [
      ask({ id: 'n1/p2', detail: JSON.stringify({ ...JSON.parse(edit), note: 'and b.rs' }) }),
      ask({ id: 'n1/p3', detail: `${edit.slice(0, 40)}…` }),
      ask({ id: 'n1/p4', action: 'run_command', detail: edit }),
    ]) {
      draw(x);
      if (buttons().some((b) => b.textContent === 'Review')) review();
      expect(card().querySelector('[data-edit-diff]')).toBeNull();
      expect(card().querySelector('.phone-card__detail')?.textContent).toBe(x.detail);
    }
  });
});

// t-4419 (UI round 5, R5-2; the round 4 close audit, gap 3): a request with something to read is short on the phone: the ask as one line
// with the edit's counts and how long it waited, then Review and Deny. Review unfolds it in place, and Allow is only beside it read whole.
describe("the phone's short request card (t-4419)", () => {
  it('shows the ask line with the counts and the wait, Review and Deny, and no Allow, until Review unfolds it', () => {
    const NOW = Date.now();
    draw(ask({ requestedAtMs: NOW - 8 * 60_000 }));
    expect(card().querySelector('[data-edit-diff]')).toBeNull();
    expect(card().querySelector('.phone-card__detail')).toBeNull();
    expect(card().querySelector('[data-ask-line] .approval-req__cmd')?.textContent).toBe('Edit · src/auth.rs');
    expect(card().querySelector('[data-ask-line] [aria-hidden]')?.textContent).toBe('+1 −1');
    expect(card().querySelector('[data-ask-line] .sr-only')?.textContent).toBe('1 line added, 1 removed');
    expect(card().querySelector('[data-ask-times]')?.textContent).toBe('asked 8 min ago');
    expect(buttons().map((b) => b.textContent)).toEqual(['Review', 'Deny']);
    review();
    expect(card().querySelector('[data-edit-diff]')).not.toBeNull();
    expect(card().querySelector('[data-ask-line]')).toBeNull();
    expect(buttons().map((b) => b.textContent)).toContain('Allow');
    // Unfolding moved the card: the dwell starts again, so a second tap where Review was never lands on Allow.
    const allow = buttons().find((b) => b.textContent === 'Allow')!;
    expect(allow.getAttribute('aria-disabled')).toBe('true');
  });

  it('denies from the short card without unfolding it', () => {
    vi.useFakeTimers();
    try {
      const answers: boolean[] = [];
      act(() => root.render(<PhoneHome view="needs" agents={[agent]} machines={machines} approvals={[ask({})]} onResolve={(_, ok) => { answers.push(ok); return true; }} link="live" onOpen={() => {}} />));
      act(() => { vi.advanceTimersByTime(2000); });
      act(() => buttons().find((b) => b.textContent === 'Deny')!.click());
      expect(answers).toEqual([false]);
    } finally { vi.useRealTimers(); }
  });

  it('keeps a plain ask whole with Deny and Allow', () => {
    draw(ask({ action: 'run_command', detail: 'npm test' }));
    expect(card().querySelector('[data-ask-line]')).toBeNull();
    expect(buttons().map((b) => b.textContent)).toEqual(expect.arrayContaining(['Deny', 'Allow']));
    expect(buttons().some((b) => b.textContent === 'Review')).toBe(false);
  });

  // t-11613: Needs you is Home's list; the top bar says Home, and the cards have no heading over them (t-4479), only the section's name.
  it('puts no Needs you heading over the requests on Home', () => {
    draw(ask({}));
    expect(host.querySelector('h1')?.textContent).toBe('Home');
    expect([...host.querySelectorAll('h1, h2')].filter((h) => h.textContent?.startsWith('Needs you'))).toHaveLength(0);
    expect(host.querySelector('.phone-section')?.getAttribute('aria-label')).toBe('Needs you');
  });

  it('says that a request was shortened, beside its answers (F518955)', () => {
    const cut = (id: string, detail: string) => {
      draw(ask({ id, detail }));
      if (buttons().some((b) => b.textContent === 'Review')) review();
      expect(card().querySelector('.phone-card__detail')?.textContent).toBe(detail);
      return !!card().querySelector('[data-request-cut]');
    };
    expect([cut('n1/c1', '{"files":["src/a.ts","src/b…'), cut('n1/c2', '{"files":["src/a.ts","src/b.ts"]}')]).toEqual([true, false]);
  });

  it("draws a plan as its text, with the input as it came one tap away (F518957)", () => {
    draw(ask({ id: 'n1/pl', action: 'Ready to code?', detail: JSON.stringify({ plan: '1. Go\n2. Push' }) }));
    if (buttons().some((b) => b.textContent === 'Review')) review();
    expect(card().querySelector('[data-ask-plan]')?.textContent).toBe('1. Go\n2. Push');
    expect(card().querySelector('.phone-card__detail')).toBeNull();
    expect(card().querySelector('details')?.hasAttribute('open')).toBe(false);
  });
});
