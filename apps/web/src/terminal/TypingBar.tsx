import { useContext, useEffect, useState, useSyncExternalStore } from 'react';
import { t } from '../i18n';
import { grantFailureKey } from '../net/useGrantFlow';
import type { TypingGate } from './source';
import { TypingOkContext } from './typingOk';

const noState = { holding: false, held: 0, cut: false, answering: false };
const never = () => () => {};

// t-3728 (ADR-0041 Amendment B, C): the machine wants the owner's OK before it takes typing into this terminal. A bar over the top of
// the terminal (never beside it: the terminal keeps its size) says so; the keys typed meanwhile wait (typingHold.ts) and are typed on
// Allow, Not now (or Esc) drops them. The keyboard stays in the terminal, so nothing typed ahead can press Allow: it takes a click or a
// tap. The terminal keeps Tab as input, so from the keyboard only Esc (Not now) is reached; a keyboard path to Allow is a follow-up.
// A window without a key on this device cannot sign: its Try again sends the held keys once more, for an OK given on another device.
export function TypingBar({ gate, agent, onAnswered }: { gate: TypingGate | undefined; agent?: string; onAnswered: () => void }) {
  const give = useContext(TypingOkContext);
  const state = useSyncExternalStore(gate ? gate.subscribe : never, gate ? gate.state : () => noState);
  const [failed, setFailed] = useState<string | undefined>();
  const busy = state.answering;
  // A new question (the hold started again) starts without the last one's failure.
  useEffect(() => { if (!state.holding) setFailed(undefined); }, [state.holding]);
  if (!gate || !state.holding) return null;
  const allow = async () => {
    if (!give || busy) return;
    gate.answer(true);
    setFailed(undefined);
    try {
      await give(gate.node, gate.ask);
      gate.release();
      onAnswered();
    } catch (e) {
      gate.answer(false);
      setFailed(grantFailureKey(e));
    }
  };
  const later = () => { if (busy) return; gate.drop(); onAnswered(); };
  const retry = () => { gate.retry(); onAnswered(); };
  return (
    <div role="status" aria-live="polite" aria-busy={busy || undefined} className="terminal-typing" data-typing-bar>
      <div className="terminal-typing__text">
        <strong>{agent ? t('typing-bar-title', { agent }) : t('typing-bar-title-here')}</strong>
        <span className="text-muted">{state.cut ? t('typing-bar-held-cut', { count: state.held }) : t('typing-bar-held', { count: state.held })}</span>
        {!give && <span>{t('typing-bar-cannot')}</span>}
        {failed && <span role="alert">{t(failed)}</span>}
      </div>
      <div className="terminal-typing__actions">
        <button type="button" className="button" disabled={busy} onClick={later}>{t('typing-bar-later')}</button>
        {give && <button type="button" className="button button--primary" disabled={busy} onClick={() => void allow()}>{busy ? t('grant-allowing') : t('typing-bar-allow')}</button>}
        {!give && <button type="button" className="button" onClick={retry}>{t('typing-bar-retry')}</button>}
      </div>
    </div>
  );
}
