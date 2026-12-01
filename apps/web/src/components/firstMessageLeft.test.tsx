// @vitest-environment jsdom
// ADR-0145: a first message typed into a terminal agent's box but not entered is named in the agent's pane, in neutral words.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import { clearInstructions, queueInstruction, settleInstruction } from '../readyAgent/instruction';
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
    expect(notes[0]!.textContent).toBe("The first message was typed into this agent's input box but could not be confirmed there, so it was not sent. It is still there: finish it there.");
  });
});
