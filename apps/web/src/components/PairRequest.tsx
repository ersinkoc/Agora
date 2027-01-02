import { useRequestFocus } from './conversationFocus';
import { useCallback, useEffect, useReducer, useRef, useState } from 'react';
import { useAnswerGuard, type AnswerGuard } from './useAnswerGuard';
import { t } from '../i18n';
import { fingerprint } from '../net/devices';
import { span } from '../net/fleet';
import { Icon } from './Icon';
import { MoreBelow } from './MoreBelow';
import { AnswerButton } from './AnswerButton';
import { Button } from './kit';
import { initialPairCard, isolated, MIN_THINK_MS, pairCardReducer, pairTitle, peerText, systemName, type PairCardState, type PairRequestModel, type PairBefore } from './pairChoice';
import { RequestWaiting } from './RequestWaiting';

/** What the hub answered when the owner decided: `taken` is `pair.state name_in_use` (the name already belongs to an enrolled machine). */
/** `unanswered`: nobody knows whether the answer arrived (t-18853). */
export type PairAnswer = 'ok' | 'taken' | 'failed' | 'trust-failed' | 'unanswered' | PairBefore;

// ADR-0065 decision 3a: a machine that wants to join, or a browser on another machine that wants to sign in, waits for the owner's
// answer in a window they are already signed in to. The card names who asks and from where, and shows the number the other screen
// shows: the number is what ties this card to the machine or browser in front of the person, so they approve only when both match.
// Approving takes two presses ("Numbers match…", then "Yes, they match"), so a reflex click never lets a machine in. A deny, or a mismatch
// on the other side, ends that request; asking again starts a new one with a new number. Nothing here is stored: the number lives in this
// component's props and nowhere else.
type PairProps = {
  guard?: AnswerGuard;
  request: PairRequestModel & { expiresMs?: number; nameTaken?: boolean };
  // Shown in place (the gallery, the queue) instead of floating over the window.
  inline?: boolean;
  // As wide as its page (My machines): who asks at the start, the number and its presses at the end; narrow, they stack as usual.
  wide?: boolean;
  // `approve` answers yes; `replace` says an enrolled machine of the same name is replaced. Resolves to what the hub said.
  // `alsoTrust`: the owner also trusts the browser's device on their machines (A5.2), only ever true for a card that carries a device.
  onAnswer: (approve: boolean, replace: boolean, alsoTrust: boolean) => Promise<PairAnswer>;
  // This window can sign the endorsement (it is a device their machines trust): a card with a device then offers "Also trust it".
  trust?: boolean;
  // The link to the hub is not live: an answer cannot be sent, and the card says so.
  offline?: boolean;
  // The time to count down from; by default the clock, once a second.
  now?: number;
  // Other floating requests wait behind this one. Pass zero too, to reserve the counter's line.
  moreWaiting?: number;
  // Puts a floating card off without answering the request. Inline cards keep their existing controls.
  onLater?: () => void;
};

export function PairRequest(props: PairProps) {
  return props.guard ? <PairRequestInner key={props.request.id} {...props} guard={props.guard} />
    : <SinglePairRequest key={props.request.id} {...props} />;
}

// A floating request or one opened on its own has no list to supply the dwell.
function SinglePairRequest(props: PairProps) {
  const { request: r } = props;
  const guard = useAnswerGuard([], () => JSON.stringify([r.id, r.nameTaken, props.moreWaiting]), props.offline);
  return <PairRequestInner {...props} guard={guard} />;
}

function PairRequestInner({ guard, request, onAnswer, trust, inline, wide, offline, now: clock, moreWaiting, onLater }: PairProps & { guard: AnswerGuard }) {
  const [state, act] = useReducer(pairCardReducer, initialPairCard);
  const [ticked, setTicked] = useState(() => Date.now());
  // A5.2: the browser's device code, computed here from its key (never taken from the hub), and the choice to trust it, unticked to start (the owner ticks it only after comparing the fingerprint).
  const [print, setPrint] = useState<string | undefined>();
  const [alsoTrust, setAlsoTrust] = useState(false);
  const key = request.device?.publicKey;
  useEffect(() => {
    let stop = false;
    setPrint(undefined);
    if (key) void fingerprint(key).then((p) => { if (!stop) setPrint(p); }, () => undefined);
    return () => { stop = true; };
  }, [key]);
  const offer = !!trust && !!request.device && print !== undefined;
  const counting = clock === undefined && request.expiresMs !== undefined;
  useEffect(() => {
    if (!counting) return;
    const timer = setInterval(() => setTicked(Date.now()), 1000);
    return () => clearInterval(timer);
  }, [counting]);
  // The question has been up long enough to answer: a double-click on Approve must not reach the yes.
  useEffect(() => {
    if (state.step !== 'confirm') return;
    const timer = setTimeout(() => act({ type: 'armed' }), MIN_THINK_MS);
    return () => clearTimeout(timer);
  }, [state.step]);
  const mounted = useRef(true);
  const busyRef = useRef(false);
  // Set on every mount (StrictMode mounts, cleans up and mounts again in development), cleared when it goes.
  useEffect(() => { mounted.current = true; return () => { mounted.current = false; busyRef.current = false; }; }, []);
  const send = async (approve: boolean) => {
    // Only a send the steps allow goes out (a yes only from the question once it is armed).
    if (!guard.ready() || busyRef.current || pairCardReducer(state, { type: 'send', approve }) === state) return;
    busyRef.current = true;
    act({ type: 'send', approve });
    const r = await onAnswer(approve, approve && !!request.nameTaken && state.replace, approve && offer && alsoTrust).catch((): PairAnswer => 'failed');
    busyRef.current = false;
    if (mounted.current) act({ type: 'answered', answer: r });
  };
  return <PairCardView waiting={!guard.ready()} onHeightChange={guard.restart} request={request} state={state} inline={inline} wide={wide} offline={offline} now={clock ?? ticked} moreWaiting={moreWaiting} onLater={onLater}
    print={print} trust={offer ? { on: alsoTrust, set: setAlsoTrust } : undefined}
    onApprove={() => { if (guard.ready()) act({ type: 'approve' }); }} onBack={() => act({ type: 'back' })} onSend={(a) => void send(a)} onReplace={(on) => act({ type: 'replace', on })} />;
}

// The card as a pure function of its state (render is pure): what it shows for the request, the clock, the link and the owner's steps.
export function PairCardView({ waiting, onHeightChange, request, state, inline, wide, offline, now, onApprove, onBack, onSend, onReplace, moreWaiting, onLater, print, trust }: {
  request: PairRequestModel & { expiresMs?: number; nameTaken?: boolean };
  state: PairCardState;
  inline?: boolean;
  waiting?: boolean;
  onHeightChange?: () => void;
  wide?: boolean;
  offline?: boolean;
  now: number;
  onApprove: () => void;
  onBack: () => void;
  onSend: (approve: boolean) => void;
  onReplace: (on: boolean) => void;
  moreWaiting?: number;
  onLater?: () => void;
  // A5.2: the device code of the browser's key, and the choice to trust that device too (only when this window can sign it).
  print?: string;
  trust?: { on: boolean; set: (on: boolean) => void };
}) {
  const { step, failed, replace, trustFailed, unsure, before } = state;
  const box = useRequestFocus<HTMLElement>();
  // A join may expire or gain a Replace choice above an answer (T44). Watch the box itself:
  // a countdown tick at the same height must not keep the answers below it locked.
  const watchHeight = useCallback((card: HTMLElement | null) => {
    box.current = card;
    if (!card || !onHeightChange || typeof ResizeObserver === 'undefined') return;
    let height: number | undefined;
    const observer = new ResizeObserver(([entry]) => {
      const next = entry?.borderBoxSize[0]?.blockSize;
      if (next === undefined) return;
      if (height !== undefined && next !== height) onHeightChange();
      height = next;
    });
    observer.observe(card, { box: 'border-box' });
    return () => observer.disconnect();
  }, [box, onHeightChange]);
  const name = peerText(request.name);
  const left = request.expiresMs === undefined ? undefined : Math.max(0, Math.ceil((request.expiresMs - now) / 1000));
  const expired = left === 0;
  // Replace is a choice only when the hub said the name is taken (`pair.state name_in_use`), and it starts unticked every time.
  const taken = !!request.nameTaken;
  const id = `pair-request-${request.id}`;
  const blocked = !!offline || expired;
  const why = offline ? 'pair-offline' : expired ? 'pair-ran-out' : undefined;
  const digits = /^\d{6}$/.test(request.number) ? [request.number.slice(0, 3), request.number.slice(3)] : [request.number];
  const busy = step === 'busy' || step === 'sent';
  const later = !inline && !wide && onLater ? <Button disabled={busy} onClick={onLater}>{t('attention-later')}</Button> : undefined;
  // A request that waits on the owner: the "needs you" tint and hairline, an icon chip, never a bar on one side (ADR-0102). Floating, it is
  // an overlay and takes the one overlay shadow.
  const where = wide ? 'pair-card--wide w-full ' : inline ? 'w-full max-w-[24rem] ' : 'pair-card--float fixed bottom-4 end-4 z-40 w-[min(24rem,calc(100vw-2rem))] ';
  return (
    <section ref={watchHeight} role="dialog" tabIndex={-1} aria-labelledby={id} aria-describedby={`${id}-compare`} className={`${where}pair-card kit-tone-needs`}>
      <div className="pair-card__who">
        <div className="flex items-center gap-2.5">
          <span aria-hidden className="kit-chip"><Icon name={request.kind === 'machine' ? 'machine' : 'globe'} /></span>
          <h2 id={id} className="m-0 flex-1 text-sm font-semibold tracking-normal text-ink normal-case">{pairTitle(request)}</h2>
        </div>
        {/* Who asks, one fact for each row. The name and the system are what the other side says about itself; the address is what the
            hub saw. They never share a sentence, so one cannot pass for another. Each is isolated (`bdi`) so text that runs the other way
            cannot reorder the labels around it. */}
        <dl id={`${id}-facts`} className="m-0 grid grid-cols-[auto_1fr] gap-x-3 gap-y-1 text-xs">
          <dt className="text-muted">{t('pair-name')}</dt>
          <dd className="m-0 min-w-0 break-words text-ink"><bdi>{name}</bdi></dd>
          {request.kind === 'machine' && systemName(request.os) && (<>
            <dt className="text-muted">{t('pair-system')}</dt>
            <dd className="m-0 min-w-0 break-words text-ink"><bdi>{peerText(systemName(request.os))}</bdi></dd>
          </>)}
          <dt className="text-muted">{t('pair-address')}</dt>
          <dd className="m-0 min-w-0 break-words font-mono text-ink">{request.address ? <bdi dir="ltr">{peerText(request.address)}</bdi> : <span className="font-sans text-muted">{t('pair-address-unknown')}</span>}</dd>
        </dl>
        {left !== undefined && !expired && <p className="m-0 text-xs text-muted" role="timer">{t('pair-expires-in', { time: span(left * 1000) })}</p>}
      </div>
      <div className="pair-card__decide">
        <div className="grid gap-1">
          <span className="text-xs text-muted">{t('pair-number')}</span>
          <span dir="ltr" className="pair-number">
            {digits.map((d, i) => <span key={i}>{d}</span>)}
          </span>
          {print && (<>
            <span className="text-xs text-muted">{t('device-fingerprint')}</span>
            <span dir="ltr" className="pair-print">{print}</span>
          </>)}
          <span id={`${id}-compare`} className="text-xs text-muted">{t(request.kind === 'machine' ? 'pair-machine-compare' : print ? 'pair-browser-compare-print' : 'pair-browser-compare')}</span>
        </div>
        {trust && !expired && (
          <label className="flex items-start gap-2 text-xs text-ink">
            <input type="checkbox" className="mt-0.5" checked={trust.on} disabled={busy || blocked} onChange={(e) => trust.set(e.target.checked)} />
            <span><strong className="font-semibold">{t('pair-trust')}</strong><br /><span className="text-muted">{t('pair-trust-why')}</span></span>
          </label>
        )}
        {taken && !expired && (
          <label className="flex items-start gap-2 text-xs text-ink">
            <input type="checkbox" className="mt-0.5" checked={replace} disabled={busy || blocked} onChange={(e) => onReplace(e.target.checked)} />
            <span><strong className="font-semibold">{t('pair-replace')}</strong><br /><span className="text-muted">{t('pair-replace-why', { name: isolated(request.name) })}</span></span>
          </label>
        )}
        {failed && <p role="alert" className="m-0 text-danger">{t(trustFailed ? 'pair-trust-failed' : 'pair-failed')}</p>}
        {unsure && <p role="alert" className="m-0 text-danger">{t('pair-uncertain')}</p>}
        {before && <p role="alert" className="m-0 text-danger">{t(`pair-${before}`)}</p>}
        {why && <p id={`${id}-why`} className="m-0 text-xs text-muted">{t(why)}</p>}
        {step === 'sent' && <p role="status" className="m-0 text-xs text-muted">{t('pair-sent')}</p>}
        {/* The question has a place of its own above the buttons, so the buttons never move when it appears: the yes is not under the
            pointer that pressed Approve. */}
        <p role={step === 'confirm' ? 'alert' : undefined} className="m-0 min-h-[1.25rem] text-xs font-semibold text-ink">{step === 'confirm' ? t(print ? 'pair-confirm' : 'pair-confirm-number') : ''}</p>
        {step === 'confirm' ? (
          <div className="flex flex-wrap justify-end gap-2">
            {later}
            <Button onClick={onBack}>{t('pair-back')}</Button>
            <AnswerButton variant="primary" disabled={blocked || !state.armed} aria-disabled={waiting || undefined} aria-describedby={why ? `${id}-why` : undefined} onClick={waiting ? undefined : () => onSend(true)}>{t('pair-confirm-yes')}</AnswerButton>
          </div>
        ) : (
          <div className="flex flex-wrap justify-end gap-2">
            {later}
            <AnswerButton disabled={busy || blocked} aria-disabled={waiting || undefined} aria-describedby={why ? `${id}-why` : undefined} onClick={waiting ? undefined : () => onSend(false)}>{t('pair-deny')}</AnswerButton>
            <AnswerButton variant="primary" disabled={busy || blocked} aria-disabled={waiting || undefined} aria-describedby={why ? `${id}-why` : undefined} onClick={waiting ? undefined : onApprove}>{t('pair-approve')}</AnswerButton>
          </div>
        )}
        {moreWaiting !== undefined && <RequestWaiting count={moreWaiting} />}
      </div>
      {/* t-19032: floating, it may be higher than a small phone's window, its answers below the edge. On a page the page scrolls. */}
      {!inline && !wide && <MoreBelow from={`${id}-facts`} />}
    </section>
  );
}
