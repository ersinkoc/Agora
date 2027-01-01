import { AnswerButton } from './AnswerButton';
import { useEffect, useLayoutEffect, useRef, useState, type RefObject } from 'react';
import { useAnswerGuard, type AnswerGuard } from './useAnswerGuard';
import { t } from '../i18n';
import { span } from '../net/fleet';
import type { PairCard, PairRecent, PairWindow } from '../net/pairing';
import { PairRequest, type PairAnswer } from './PairRequest';
import { isolated } from './pairChoice';

// What the window gives the console and the phone list to show machines that ask to join (ADR-0065). Built from `PairState` only for an
// owner's session, so a screen that gets one may show it as it is.
export interface PairingUi {
  cards: readonly PairCard[];
  recent: readonly PairRecent[];
  /** The hub's switch; undefined until it has said. */
  window?: PairWindow;
  /** The link to the hub is not live. */
  offline: boolean;
  /** The hub reports that its listener accepts direct connections from this computer only; absent for older hubs. */
  loopbackOnly?: boolean;
  /** `alsoTrust`: the owner also trusts the browser's device on their machines (ADR-0067 Amendment A5.2). */
  onAnswer: (card: PairCard, approve: boolean, replace: boolean, alsoTrust?: boolean) => Promise<PairAnswer>;
  /** This window is a device the owner's machines trust, so it can sign the endorsement a card with a device offers. */
  canTrust?: boolean;
  /** Opens the 10-minute window / closes it; resolve to whether the hub did it, or reject when nobody knows. */
  onOpen?: () => Promise<boolean>;
  onClose?: () => Promise<boolean>;
}

// The full cards, one after the other. Used where there is no queue to put them in (the phone list, a page that is not Home).
type PairList = { aboveBoxes?: readonly RefObject<HTMLElement | null>[]; ui: PairingUi; inline?: boolean; wide?: boolean; now?: number; guard?: AnswerGuard };

export function PairCards(props: PairList) {
  if (!props.ui.cards.length) return null;
  return props.guard ? pairRows(props, props.guard) : <JoinList {...props} />;
}

function JoinList(props: PairList) {
  const guard = useAnswerGuard([], () => JSON.stringify(props.ui.cards.map(c => [c.id, c.nameTaken])), props.ui.offline);
  useLayoutEffect(() => {
    const boxes = props.aboveBoxes?.flatMap(ref => ref.current ? [ref.current] : []) ?? [];
    if (!boxes.length || typeof ResizeObserver === 'undefined') return;
    const heights = new Map<Element, number>(boxes.map(box => [box, box.getBoundingClientRect().height]));
    const observer = new ResizeObserver(entries => {
      let moved = false;
      for (const entry of entries) {
        const height = entry.borderBoxSize?.[0]?.blockSize ?? entry.target.getBoundingClientRect().height;
        if (heights.get(entry.target) !== height) {
          heights.set(entry.target, height);
          moved = true;
        }
      }
      // restart clears the readiness ref before React draws: both Allow and Deny reject an already queued press.
      if (moved) guard.restart();
    });
    for (const box of boxes) observer.observe(box, { box: 'border-box' });
    return () => observer.disconnect();
  }, [props.aboveBoxes, guard.restart]);
  return pairRows(props, guard);
}

function pairRows({ ui, inline = true, wide, now }: PairList, guard: AnswerGuard) {
  return <>{ui.cards.map((c) => <PairRequest key={c.id} guard={guard} inline={inline} wide={wide} now={now} request={c}
    offline={ui.offline} trust={ui.canTrust} onAnswer={(a, r, tr) => ui.onAnswer(c, a, r, tr)} />)}</>;
}

// "A machine named X was approved": one line each, a little while after the request ended. The name is what the machine called itself.
// Messages are formatted without Fluent's own isolation, so the name goes in between Unicode isolates (`isolated`) and cannot reorder
// the words around it.
export function PairRecentList({ recent }: { recent: readonly PairRecent[] }) {
  if (recent.length === 0) return null;
  return (
    <ul className="pair-recent" aria-label={t('pair-recent')}>
      {recent.map((r) => <li key={r.id + r.at} className="pair-recent__line">{t(`pair-result-${r.outcome}`, { name: isolated(r.name) })}</li>)}
    </ul>
  );
}

// The hub's switch for new machines: closed, with a button to open it for 10 minutes; or open, with the time left and a Close button.
export function PairWindowControl({ ui, now: clock, intro }: { ui: PairingUi; now?: number; intro?: boolean }) {
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState<'no' | 'uncertain'>();
  const [ticked, setTicked] = useState(() => Date.now());
  const open = !!ui.window?.open;
  useEffect(() => {
    if (!open || clock !== undefined) return;
    const timer = setInterval(() => setTicked(Date.now()), 1000);
    return () => clearInterval(timer);
  }, [open, clock]);
  const now = clock ?? ticked;
  const runGen = useRef(0);
  const busyRef = useRef(false);
  // Only when the control goes: `ui`'s functions are new on every draw (and the switch's own answer changes them), so a reset keyed on them
  // would drop "it did not work" at once and let a second click through.
  const hasAction = !!(ui.onOpen || ui.onClose);
  useEffect(() => {
    runGen.current++;
    busyRef.current = false;
    setBusy(false);
    setFailed(undefined);
    return () => { runGen.current++; busyRef.current = false; };
  }, [ui.offline, hasAction]);
  const run = async (f: (() => Promise<boolean>) | undefined) => {
    if (!f || busyRef.current) return;
    busyRef.current = true;
    const gen = ++runGen.current;
    setBusy(true);
    const went = await f().then((ok) => (ok ? undefined : 'no' as const), () => 'uncertain' as const);
    if (runGen.current !== gen) return;
    busyRef.current = false;
    setFailed(went);
    setBusy(false);
  };
  const left = ui.window ? Math.max(0, ui.window.closesAtMs - now) : 0;
  const reason = ui.offline ? t('pair-offline') : undefined;
  if (!hasAction) return null;
  return (
    <div className="pair-window" role="group" aria-label={t('pair-window-label')}>
      {open ? <>
        <p className="m-0 text-sm text-ink" role="status">{t('pair-window-open', { time: span(left) })}</p>
        <p className="m-0 text-xs text-muted">{t('pair-window-open-help')}</p>
        <div className="flex flex-wrap items-center gap-2">
          <button type="button" className="button" disabled={busy || ui.offline} onClick={() => void run(ui.onClose)}>{t('pair-window-close')}</button>
          {reason && <span className="text-xs text-muted">{reason}</span>}
        </div>
      </> : <>
        {intro && <p className="m-0 text-xs text-muted">{t('pair-window-help')}</p>}
        <div className="flex flex-wrap items-center gap-2">
          <AnswerButton bare className="button button--primary" disabled={busy || ui.offline || !ui.onOpen} onClick={() => void run(ui.onOpen)}>{t('pair-window-allow')}</AnswerButton>
          {reason && <span className="text-xs text-muted">{reason}</span>}
        </div>
      </>}
      {ui.loopbackOnly === true && <p className="m-0 text-xs text-muted" data-pair-loopback>{t('pair-window-loopback')}</p>}
      {failed && <p role="alert" className="m-0 text-xs text-danger">{t(failed === 'no' ? 'pair-window-failed' : 'pair-window-uncertain')}</p>}
    </div>
  );
}
