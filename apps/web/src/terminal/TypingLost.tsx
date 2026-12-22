import { useSyncExternalStore } from 'react';
import { t } from '../i18n';
import type { TypingLostGate } from './source';

const never = () => () => {};

// F518222: what was typed may not have reached the machine, or there is no link and it is not sent. In the typing bar's own place, over
// the top of the terminal: the terminal keeps its size (a resize would reach the agent). It shows nothing of what was typed. While the
// typing bar asks for the owner's OK (`asking`), the keys wait there and this line stays away: one line at a time.
// It asks the person to look at the screen, so it must not cover the line they typed: with the cursor in the upper half the terminal
// draws it in the column over its bottom instead (TerminalView.tsx).
export const useTypingLost = (gate: TypingLostGate | undefined) =>
  useSyncExternalStore(gate ? gate.subscribe : never, gate ? gate.state : () => 'none' as const);

export function TypingLost({ gate, asking, onClosed }: { gate: TypingLostGate | undefined; asking: boolean; onClosed: () => void }) {
  const state = useTypingLost(gate);
  if (!gate || asking || state === 'none') return null;
  return (
    // As the typing bar: a press on it never takes the keyboard from the terminal.
    <div className="terminal-typing" data-typing-lost={state} onMouseDown={(e) => e.preventDefault()}>
      <div className="terminal-typing__text" role="status" aria-live="polite">
        {t(state === 'away' ? 'typing-lost-away' : 'typing-lost-maybe')}
      </div>
      <div className="terminal-typing__actions">
        <button type="button" className="button" onClick={() => { gate.dismiss(); onClosed(); }}>{t('typing-lost-close')}</button>
      </div>
    </div>
  );
}
