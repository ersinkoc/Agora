// @vitest-environment jsdom
// t-10753 (polish survey of 0.3.86): an agent whose machine was away read "Idle" in its head as if that were now, its chat said
// "Nothing said yet. Tell it what to do below." above the line that says the box waits for the machine, and a terminal agent's
// Conversation said "Loading earlier messages…" for as long as the machine stayed away. The agent view now says the machine is away,
// leaves out the invitation, and asks for the kept lines only once the machine is back.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { TerminalEvent } from '../terminal/frames';
import { shownState } from './StateBadge';
import { TerminalHistory } from './TerminalHistory';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const agent = { state: 'idle' as const };
const now = Date.UTC(2026, 11, 18, 12, 0, 0);

describe('shownState with the agent\'s machine', () => {
  it('says the machine is away, with when it was last seen, never the last known state', () => {
    const shown = shownState(agent, { online: false, lastSeenMs: now - 5 * 60_000 }, now);
    expect(shown.state).toBe('unknown');
    expect(shown.short).toBe(t('agent-machine-away'));
    expect(shown.word).toContain(t('agent-machine-away'));
    expect(shown.word).toMatch(/5 minutes ago/);
    expect(shownState(agent, { online: false }, now).word).toBe(t('agent-machine-away'));
  });

  it('keeps the agent\'s own state with its machine there, without a machine, and for a closed agent', () => {
    expect(shownState(agent, { online: true, lastSeenMs: now }, now)).toEqual({ state: 'idle' });
    expect(shownState(agent)).toEqual({ state: 'idle' });
    expect(shownState({ state: 'finished', closed: true, exitCode: 0 }, { online: false }, now)).toEqual({ state: 'finished' });
  });

  it('is written in Turkish too', () => {
    setLanguage('tr');
    const shown = shownState(agent, { online: false, lastSeenMs: now - 5 * 60_000 }, now);
    expect(shown.short).toBe('Makine çevrim dışı');
    expect(shown.word).toMatch(/^Makine çevrim dışı, son görülme: 5 dakika önce$/);
  });
});

describe('a terminal agent\'s Conversation while its machine is away', () => {
  const bytes = (s: string) => new TextEncoder().encode(s);
  it('asks for nothing and says when the lines come, then reads them once the machine is back', () => {
    const connect = vi.fn((fn: (e: TerminalEvent) => void) => {
      fn({ type: 'snapshot', bytes: bytes('live'), history: bytes('kept line\r\n') });
      return { sendInput: vi.fn(), resize: vi.fn(), close: vi.fn() };
    });
    const source = { connect };
    act(() => root.render(<TerminalHistory source={source} away="desk" />));
    expect(connect).not.toHaveBeenCalled();
    const said = host.querySelector('[role="status"]')?.textContent ?? '';
    expect(said).toContain('desk');
    expect(said).not.toBe(t('chat-older-loading'));
    expect(host.querySelector('button[aria-label]')?.hasAttribute('disabled')).toBe(true);

    act(() => root.render(<TerminalHistory source={source} />));
    expect(connect).toHaveBeenCalledOnce();
    expect(host.querySelector('pre')?.textContent).toBe('kept line');

    // Lines already read stay while the machine is away again.
    act(() => root.render(<TerminalHistory source={source} away="desk" />));
    expect(connect).toHaveBeenCalledOnce();
    expect(host.querySelector('pre')?.textContent).toBe('kept line');
  });
});
// The prompt box's part (no invitation above the waiting line, the session row's word) is in promptBox.test.tsx.
