import { AnswerButton } from '../components/AnswerButton';
import { type KeyboardEvent, useContext, useEffect, useId, useRef, useState, useSyncExternalStore } from 'react';
import { SegmentedControl, Toggle } from '../components/kit';
import { t } from '../i18n';
import { registerCommand } from '../keys/registry';
import { reachesPastTerminal, strokeOf } from '../keys/strokes';
import { grantFailureKey } from '../net/useGrantFlow';
import type { TypingGate } from './source';
import { TYPING_MINUTES, offeredScope, readTypingChoice, saveTypingChoice, typingAsk, type TypingChoice, type TypingMinutes, type TypingPlaces, type TypingScope } from './typingChoice';
import { grantsChanged, onGrantsGiven } from './typingGrant';
import { TypingNeverAsk } from './TypingNeverAsk';
import { MachineTypingContext, TypingOkContext, TypingOwnerContext } from './typingOk';

const noState = { holding: false, held: 0, cut: false, answering: false };

// t-4565: the bars on screen, and the one command that moves the keyboard to one (Ctrl+Shift+X, keys/commands.ts). It takes the bar of
// the terminal that has the keyboard, or the only bar there is; with none (or several and the keyboard in none of their terminals) the
// command cannot act, so its key goes on as if it were not bound.
const bars = new Set<HTMLElement>();
let unregister: (() => void) | undefined;
function barToFocus(): HTMLElement | undefined {
  const on = [...bars].filter((b) => b.isConnected);
  const here = document.activeElement;
  return on.find((b) => !!here && !!b.closest('.terminal-frame')?.contains(here)) ?? (on.length === 1 ? on[0] : undefined);
}
function trackBar(el: HTMLElement): () => void {
  bars.add(el);
  unregister ??= registerCommand('typing.focus-bar', { run: () => barToFocus()?.focus(), get available() { return !!barToFocus(); } });
  return () => { bars.delete(el); if (bars.size === 0) { unregister?.(); unregister = undefined; } };
}
// What Tab moves through in the bar, in order.
const FOCUSABLE = 'button:not([disabled]), [role=radio][tabindex="0"]:not([disabled]), [role=switch]:not([disabled]), input:not([disabled])';
const never = () => () => {};

// t-3728 (ADR-0041 Amendment B, C): the machine wants the owner's OK before it takes typing into this terminal. A bar over the top of
// the terminal (never beside it: the terminal keeps its size) says so; the keys typed meanwhile wait (typingHold.ts) and are typed on
// Allow, Not now (or Esc) drops them. The keyboard stays in the terminal, so nothing typed ahead can press Allow: it takes a click or a
// tap. The terminal keeps Tab as input, so from the terminal only Esc (Not now) is reached; Ctrl+Shift+X (⌘⇧X) moves the keyboard to
// the bar itself (t-4565), and from there Tab reaches its choices, Not now and Allow.
// A window without a key on this device cannot sign: its Try again sends the held keys once more, for an OK given on another device.
// A click on the bar does not take the keyboard from the terminal either (choosing 4 h and typing on types into the terminal).
// The owner picks how long, how far and whether messages come with it (typingChoice.ts); the sentence under the choices states the
// grant Allow signs, built from the same ask. The last choice is this device's next default.
// t-3854: the owner's bar also offers "Never ask on this machine…", a sheet that says what to run on the machine itself
// (TypingNeverAsk.tsx); the window never turns asking off. A member's or viewer's bar does not offer it.
export function TypingBar({ gate, agent, places = {}, onAnswered }: {
  gate: TypingGate | undefined; agent?: string; places?: TypingPlaces; onAnswered: () => void;
}) {
  const give = useContext(TypingOkContext);
  // The owner gives any OK; a member (t-3777) only for an agent in its own projects, never for the whole machine (the hub refuses
  // that). A window that cannot says why: no key on the owner's device, or only the owner can.
  const owner = useContext(TypingOwnerContext);
  // ADR-0041 Amendment C (t-3922): what the machine last reported, for the sheet; the bar asks whatever it says.
  const reported = useContext(MachineTypingContext).get(gate?.node ?? '');
  const state = useSyncExternalStore(gate ? gate.subscribe : never, gate ? gate.state : () => noState);
  const [failed, setFailed] = useState<string | undefined>();
  const busy = state.answering;
  const [choice, setChoice] = useState<TypingChoice>(readTypingChoice);
  const [neverOpen, setNeverOpen] = useState(false);
  const id = useId();
  const barRef = useRef<HTMLDivElement>(null);
  const busyRef = useRef(false);
  const genRef = useRef(0);
  useEffect(() => {
    genRef.current++;
    busyRef.current = false;
    setFailed(undefined);
    return () => {
      genRef.current++;
      busyRef.current = false;
    };
  }, [gate]);
  const shown = !!gate && state.holding;
  useEffect(() => (shown && barRef.current ? trackBar(barRef.current) : undefined), [shown]);
  // A new question (the hold started again) starts without the last one's failure, from this device's last choice.
  // A new question also means a grant this pane's chip shows may have ended: the machine's grants are read again.
  useEffect(() => {
    if (!state.holding) setFailed(undefined); else { setChoice(readTypingChoice()); if (gate) grantsChanged(gate.node); }
  }, [state.holding, gate]);
  // t-3818: grants given meanwhile (the restore card's Allow) may cover what waits: it is typed again, and held again if still refused.
  const holding = state.holding;
  useEffect(() => {
    if (!gate || !holding) return;
    return onGrantsGiven(gate.node, () => { if (!gate.state().answering) gate.retry(); });
  }, [gate, holding]);
  if (!gate || !state.holding) return null;
  // Only an agent's typing can widen to its project or machine; a terminal that names no agent asks for what it asked.
  const forAgent = gate.ask.scope.startsWith('agent:');
  const can = !!give && (owner || forAgent);
  const scope = forAgent ? offeredScope(!owner && choice.scope === 'machine' ? 'agent' : choice.scope, places) : 'agent';
  const ask = typingAsk(gate.ask, { ...choice, scope: forAgent ? scope : 'agent' }, places);
  const length = t('typing-ok-length', { minutes: choice.minutes });
  // The sentence names what is signed: a terminal that names no agent was refused for the whole machine, so it says the machine.
  const said: TypingScope = forAgent ? scope : ask.scope === 'node' ? 'machine' : 'agent';
  // Messages are a choice only for a wider grant (typingChoice.ts); this agent's own sentence says typing covers them.
  const messages = choice.messages && said !== 'agent';
  const means = t(`typing-ok-means-${said}${messages ? '-messages' : ''}`, {
    agent: agent ?? t('typing-ok-this-terminal'), project: places.project ?? '', machine: places.machine || t('typing-ok-this-machine'), length,
  });
  const scopes: { value: TypingScope; label: string }[] = [{ value: 'agent', label: t('typing-ok-scope-agent') }];
  if (forAgent && places.projectId) scopes.push({ value: 'project', label: t('typing-ok-scope-project', { project: places.project ?? '' }) });
  if (forAgent && places.machine && owner) scopes.push({ value: 'machine', label: t('typing-ok-scope-machine', { machine: places.machine }) });
  const allow = async () => {
    if (!give || !can || busy || busyRef.current || gate.state().answering) return;
    busyRef.current = true;
    const gen = ++genRef.current;
    const targetGate = gate;
    targetGate.answer(true);
    setFailed(undefined);
    try {
      await give(targetGate.node, ask);
      if (genRef.current !== gen) return;
      saveTypingChoice({ ...choice, scope: forAgent ? scope : choice.scope });
      targetGate.release();
      onAnswered();
    } catch (e) {
      if (genRef.current !== gen) return;
      targetGate.answer(false);
      setFailed(grantFailureKey(e));
    } finally {
      if (genRef.current === gen) busyRef.current = false;
    }
  };
  const later = () => { if (busy || busyRef.current || gate.state().answering) return; gate.drop(); onAnswered(); };
  const retry = () => { gate.retry(); onAnswered(); };
  // t-4565: with the keyboard on the bar (Ctrl+Shift+X), Tab and Shift+Tab go round its controls, Esc gives the keyboard back to the
  // terminal (the keys still wait; Not now drops them), and no other key goes on to the terminal or the window, except one that would
  // reach past a terminal too (a ⌘ key, Ctrl+Shift+letter): from the keyboard's point of view the bar is part of its terminal.
  const onKey = (e: KeyboardEvent<HTMLDivElement>) => {
    const s = strokeOf(e.nativeEvent);
    if (e.key === 'Escape' && !e.ctrlKey && !e.altKey && !e.metaKey && !e.shiftKey) { e.preventDefault(); e.stopPropagation(); onAnswered(); return; }
    if (e.key === 'Tab' && !e.ctrlKey && !e.altKey && !e.metaKey) {
      const all = [...e.currentTarget.querySelectorAll<HTMLElement>(FOCUSABLE)];
      const at = all.indexOf(document.activeElement as HTMLElement);
      const to = e.shiftKey ? (at <= 0 ? all.at(-1) : all[at - 1]) : (at < 0 || at === all.length - 1 ? all[0] : all[at + 1]);
      e.preventDefault(); e.stopPropagation(); to?.focus();
      return;
    }
    if (!s || !reachesPastTerminal(s)) e.stopPropagation();
  };
  return (
    // The bar never takes the keyboard on a press: the terminal keeps it, and what is typed next goes on into it.
    // Only the question and the count are announced; the choices announce themselves as they are reached.
    <>
    {/* t-4565: focusable from the keyboard only (Ctrl+Shift+X), as itself: a key typed right after it presses nothing. */}
    <div ref={barRef} tabIndex={-1} role="group" aria-labelledby={`${id}-title`} aria-busy={busy || undefined} className="terminal-typing" data-typing-bar
      onMouseDown={(e) => e.preventDefault()} onKeyDown={onKey}>
      <div className="terminal-typing__text">
        <div role="status" aria-live="polite" className="grid gap-0.5">
          <strong id={`${id}-title`}>{agent ? t('typing-bar-title', { agent }) : t('typing-bar-title-here')}</strong>
          <span className="text-muted">{state.cut ? t('typing-bar-held-cut', { count: state.held }) : t('typing-bar-held', { count: state.held })}</span>
        </div>
        {can && (
          <div className="terminal-typing__choices">
            <SegmentedControl<string> label={t('typing-ok-for')} disabled={busy} value={String(choice.minutes)}
              items={TYPING_MINUTES.map((m) => ({ value: String(m), label: t('typing-ok-length-short', { minutes: m }) }))}
              onChange={(v) => setChoice((c) => ({ ...c, minutes: (TYPING_MINUTES.find((m) => String(m) === v) ?? c.minutes) as TypingMinutes }))} />
            {scopes.length > 1 && (
              <SegmentedControl<TypingScope> label={t('typing-ok-who')} disabled={busy} value={scope} items={scopes}
                onChange={(v) => setChoice((c) => ({ ...c, scope: v }))} />
            )}
            {scope !== 'agent' && <span className="terminal-typing__toggle">
              <Toggle labelledBy={`${id}-messages`} disabled={busy} checked={choice.messages} onChange={(v) => setChoice((c) => ({ ...c, messages: v }))} />
              <span id={`${id}-messages`} onClick={() => { if (!busy) setChoice((c) => ({ ...c, messages: !c.messages })); }}>{t('typing-ok-messages')}</span>
            </span>}
          </div>
        )}
        {can && <span data-typing-means>{means}</span>}
        {!can && <span>{t(owner && !give ? 'typing-bar-cannot' : 'typing-bar-cannot-member')}</span>}
        {failed && <span role="alert">{t(failed)}</span>}
        {owner && <button type="button" className="link tap-target terminal-typing__never" onClick={() => setNeverOpen(true)}>{t('typing-never-open')}</button>}
      </div>
      <div className="terminal-typing__actions">
        <button type="button" className="button" disabled={busy} onClick={later}>{t('typing-bar-later')}</button>
        {can && <AnswerButton bare className="button button--primary" disabled={busy} onClick={() => void allow()}>{busy ? t('grant-allowing') : t('typing-bar-allow')}</AnswerButton>}
        {!can && <button type="button" className="button" onClick={retry}>{t('typing-bar-retry')}</button>}
      </div>
    </div>
    {/* Outside the bar: its mousedown keeps the keyboard in the terminal, which the sheet's own controls must not inherit. Closed,
        it gives the keyboard back to the terminal as an answer does (`onAnswered`), and the keys still wait. */}
    {owner && <TypingNeverAsk open={neverOpen} machine={places.machine} reported={reported} onClose={() => setNeverOpen(false)} onClosed={onAnswered} />}
    </>
  );
}
