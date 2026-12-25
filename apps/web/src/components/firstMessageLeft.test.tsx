// @vitest-environment jsdom
// ADR-0145: a first message typed into a terminal agent's box but not entered is named in the agent's pane, in neutral words.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import { clearInstructions, queueInstruction, settleInstruction } from '../readyAgent/instruction';
import { Focus } from '../pages/Focus';
import { firstFailure, firstNote, forgetMissingInstructions, instructionWaiting, onInstructionDue, READY_WAIT_MS, takeDue } from '../readyAgent/instruction';
import { FirstMessageLeft } from './FirstMessageLeft';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let root: Root;
let host: HTMLDivElement;
beforeEach(() => { setLanguage('en'); clearInstructions(); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); clearInstructions(); });

describe('a first message left in the input box', () => {
  it('is said only for the agent it was left in, once its send settled as typed', () => {
    act(() => root.render(<><FirstMessageLeft agentKey="n1/a" /><FirstMessageLeft agentKey="n1/b" /></>));
    expect(host.innerHTML).toBe('');
    act(() => { queueInstruction('n1/a', 'Hi', 0, true); queueInstruction('n1/b', 'Hi', 0, true); });
    act(() => { settleInstruction('n1/a', true, 10, true); settleInstruction('n1/b', true, 10); });
    const notes = host.querySelectorAll('[data-first-message-left]');
    expect(notes).toHaveLength(1);
    expect(notes[0]!.getAttribute('role')).toBe('note');
    expect(notes[0]!.textContent).toContain('Some or all of the first message');
    expect(notes[0]!.querySelector('[data-first-retry]')).toBeNull();
  });
  it('shows a quiet wait only after three seconds in Focus, then keeps the words until a deliberate retry', () => {
    vi.useFakeTimers();
    try {
      const agent = { id: 'n1/a', name: 'A', accent: '#fff', machine: 'm', workspace: '/w', state: 'idle' as const, preview: '', terminal: true };
      act(() => root.render(<Focus agent={agent} onBack={() => {}} />));
      act(() => queueInstruction(agent.id, 'Check the tests', Date.now(), true));
      expect(host.querySelector('[data-first-message]')).toBeNull();
      act(() => vi.advanceTimersByTime(3000));
      expect(host.querySelector('[data-first-message="waiting"]')).not.toBeNull();
      act(() => { takeDue([agent]); settleInstruction(agent.id, false); });
      act(() => vi.advanceTimersByTime(READY_WAIT_MS + 200));
      const note = host.querySelector('[data-first-message="unsent"]')!;
      expect(note?.textContent).toContain('Check the tests');
      expect(takeDue([agent])).toEqual([]);
      act(() => note.querySelector<HTMLButtonElement>('[data-first-retry]')!.click());
      expect(takeDue([agent]).map(d => d.text)).toEqual(['Check the tests']);
      expect(takeDue([agent])).toEqual([]);
      act(() => settleInstruction(agent.id, true));
      expect(host.querySelector('[data-first-message]')).toBeNull();
    } finally { vi.useRealTimers(); }
  });

  it('keeps the original words but offers no resend for a lost answer', () => {
    act(() => root.render(<FirstMessageLeft agentKey="n1/a" />));
    act(() => { queueInstruction('n1/a', 'Original'); settleInstruction('n1/a', true, Date.now(), false, true); });
    expect(host.querySelector('[data-first-message="unknown"]')?.textContent).toContain('Original');
    expect(host.querySelector('[data-first-retry]')).toBeNull();
  });
  it('tries not_ready on a quiet screen, never during a send, and clears the wait on success', () => {
    vi.useFakeTimers();
    const agent = { id: 'n1/a', name: 'A', accent: '#fff', machine: 'm', workspace: '/w', state: 'idle' as const, preview: '', terminal: true };
    const calls: string[] = [];
    const stop = onInstructionDue(() => calls.push(...takeDue([agent]).map(d => d.key)));
    try {
      queueInstruction(agent.id, 'One', Date.now(), true);
      expect(calls).toHaveLength(1);
      vi.advanceTimersByTime(24_000);
      expect(calls).toHaveLength(1);
      settleInstruction(agent.id, false, Date.now(), false, false, { key: calls[0]! });
      vi.advanceTimersByTime(2999);
      expect(calls).toHaveLength(1);
      vi.advanceTimersByTime(1);
      expect(calls).toHaveLength(2);
      expect(calls[0]).not.toBe(calls[1]);
      settleInstruction(agent.id, true, Date.now(), false, false, { key: calls[1]! });
      expect(firstNote(agent.id)).toBeUndefined();
      vi.advanceTimersByTime(READY_WAIT_MS);
      expect(calls).toHaveLength(2);
    } finally { stop(); vi.useRealTimers(); }
  });

  it('keeps unsent words for an ended agent, clears them on removal, and ignores a late answer', () => {
    const agent = { id: 'n1/a', name: 'A', accent: '#fff', machine: 'm', workspace: '/w', state: 'idle' as const, preview: '', terminal: true };
    queueInstruction(agent.id, 'One', Date.now(), true);
    takeDue([{ ...agent, closed: true }]);
    expect(firstNote(agent.id)).toMatchObject({ state: 'unsent', text: 'One' });
    forgetMissingInstructions([]);
    expect(firstNote(agent.id)).toBeUndefined();
    queueInstruction(agent.id, 'Two', Date.now(), true);
    forgetMissingInstructions([agent]);
    const old = takeDue([agent])[0]!;
    forgetMissingInstructions([]);
    expect(instructionWaiting(agent.id)).toBe(false);
    queueInstruction(agent.id, 'Three', Date.now(), true);
    settleInstruction(agent.id, true, Date.now(), true, false, { key: old.key });
    expect(takeDue([agent])[0]?.text).toBe('Three');
  });

  it('keeps a refusal returned after the deadline and dismisses it without sending', () => {
    vi.useFakeTimers();
    try {
      act(() => root.render(<FirstMessageLeft agentKey="n1/a" />));
      act(() => {
        queueInstruction('n1/a', 'Original', Date.now(), true);
        takeDue([{ id: 'n1/a', name: 'A', accent: '#fff', machine: 'm', workspace: '/w', state: 'idle', preview: '', terminal: true }]);
        vi.advanceTimersByTime(READY_WAIT_MS + 200);
        settleInstruction('n1/a', false);
      });
      expect(host.textContent).toContain('Original');
      act(() => host.querySelector<HTMLButtonElement>('[data-first-dismiss]')!.click());
      expect(firstNote('n1/a')).toBeUndefined();
      expect(instructionWaiting('n1/a')).toBe(false);
    } finally { vi.useRealTimers(); }
  });
  it('uses the same key on a quiet link after a lost reply and allows no resend when it expires', () => {
    vi.useFakeTimers();
    const agent = { id: 'n1/a', name: 'A', accent: '#fff', machine: 'm', workspace: '/w', state: 'idle' as const, preview: '', terminal: true };
    const calls: string[] = [];
    const stop = onInstructionDue(() => calls.push(...takeDue([agent]).map(d => d.key)));
    const lost = () => {
      const r = firstFailure({ code: 'node.offline', unanswered: true });
      settleInstruction(agent.id, r.reached, Date.now(), r.typed, r.unanswered, { key: calls.at(-1)! });
    };
    try {
      queueInstruction(agent.id, 'One', Date.now(), true);
      lost();
      vi.advanceTimersByTime(3000);
      expect(calls).toEqual([calls[0], calls[0]]);
      settleInstruction(agent.id, true, Date.now(), false, false, { key: calls[1]! });
      expect(firstNote(agent.id)).toBeUndefined();
      queueInstruction(agent.id, 'Two', Date.now(), true);
      vi.advanceTimersByTime(READY_WAIT_MS + 200);
      lost();
      expect(firstNote(agent.id)).toMatchObject({ state: 'unknown', text: 'Two' });
      act(() => root.render(<FirstMessageLeft agentKey={agent.id} />));
      expect(host.querySelector('[data-first-retry]')).toBeNull();
    } finally { stop(); vi.useRealTimers(); }
  });

  it.each([['node.policy_denied', 'unsent'], ['protocol.capability_missing', 'unsent'], ['node.resource_limit', 'unsent'],
    ['approval.grant_required', 'unknown'], ['adapter.no_answer', 'unknown'], ['future.code', 'unknown']])(
    'keeps the first message after %s as %s', (code, state) => {
      const agent = { id: 'n1/a', name: 'A', accent: '#fff', machine: 'm', workspace: '/w', state: 'idle' as const, preview: '', terminal: true };
      queueInstruction(agent.id, 'Check', Date.now(), true);
      const { key } = takeDue([agent])[0]!;
      const r = firstFailure({ code });
      settleInstruction(agent.id, r.reached, Date.now(), r.typed, r.unanswered, { key, refused: r.refused });
      expect(firstNote(agent.id)).toMatchObject({ state, text: 'Check' });
    });
});
