import { useContext, useEffect, useRef, useState } from 'react';
import { t } from '../i18n';
import { maybeWords } from '../net/errorText';
import { handoffSettled, type HandoffDeliveryModel } from '../net/view';
import { OWNER_MAX, plain } from './boardColumns';
import { AcknowledgeHandoffContext } from './boardContexts';

function Delivery({ delivery }: { delivery: HandoffDeliveryModel }) {
  const acknowledge = useContext(AcknowledgeHandoffContext);
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState<{ error: unknown }>();
  const gen = useRef(0);
  const busyRef = useRef(false);
  // Another delivery in this row starts afresh. Not keyed on `acknowledge`: the window gives a new function on every draw, and a reset
  // then would drop the failure notice at once and let a second click through while the first is on its way.
  useEffect(() => { gen.current++; busyRef.current = false; setBusy(false); setFailed(undefined); }, [delivery.id]);
  useEffect(() => () => { gen.current++; busyRef.current = false; }, []);

  async function clearReservation() {
    if (!acknowledge || busyRef.current) return;
    busyRef.current = true;
    const cur = ++gen.current;
    setBusy(true);
    setFailed(undefined);
    try {
      await acknowledge(delivery.id);
    } catch (error) {
      if (gen.current === cur) setFailed({ error });
    } finally {
      if (gen.current === cur) { busyRef.current = false; setBusy(false); }
    }
  }

  return (
    <li className="grid min-w-0 gap-1 text-xs text-muted">
      <span className="break-words">{t(
        delivery.acknowledged ? 'board-handoff-acknowledged' : `board-handoff-${delivery.state}`,
        { name: plain(delivery.receiver, OWNER_MAX) },
      )}</span>
      {delivery.errorCode && <code dir="ltr" className="break-words font-mono">{plain(delivery.errorCode, 64)}</code>}
      {delivery.state === 'unresolved' && !delivery.acknowledged && acknowledge &&
        <button type="button" className="kit-btn kit-btn--sm w-fit" disabled={busy}
          onClick={() => void clearReservation()}>{t('board-handoff-acknowledge')}</button>}
      {failed && delivery.state === 'unresolved' && !delivery.acknowledged && <span role="alert">{maybeWords(failed.error, 'board-task-uncertain') ?? t('board-handoff-acknowledge-failed')}</span>}
    </li>
  );
}

export function BoardHandoffs({ deliveries }: { deliveries: readonly HandoffDeliveryModel[] }) {
  if (!deliveries.length) return null;
  const active = deliveries.filter((delivery) => !handoffSettled(delivery));
  const history = deliveries.filter(handoffSettled);
  if (!active.length && history[0]) active.push(history.shift()!);
  return (
    <div className="grid min-w-0 gap-1 border-t border-line pt-1.5">
      {active.length > 0 && <ul className="m-0 grid list-none gap-1.5 p-0">
        {active.map((delivery) => <Delivery key={delivery.id} delivery={delivery} />)}
      </ul>}
      {history.length > 0 && <details className="text-xs text-muted">
        <summary className="cursor-pointer">{t('board-handoff-history')}</summary>
        <ul className="m-0 mt-1 grid list-none gap-1.5 p-0">
          {history.map((delivery) => <Delivery key={delivery.id} delivery={delivery} />)}
        </ul>
      </details>}
    </div>
  );
}
