import { useEffect, useRef, useState } from 'react';
import { t } from '../i18n';
import { Icon } from './Icon';
import { visible } from '../net/hidden';
import { caFingerprintText, takeoverUntil, type HubRecord } from '../net/hubRecord';
import { when } from '../net/time';
import { RequestWaiting } from './RequestWaiting';

// ADR-0086 step 2 (M3.9): the owner's window shows the address of their Agora as the hub would state it next (its name, the addresses
// machines reach it on, its certificate authority) and signs it with this device's key on Confirm, so machines can find it again at
// another address. Nothing is signed without the owner's click. The card comes back when the addresses change.
export function HubRecordCard({ draft, current, onConfirm, onLater, inline, moreWaiting }: {
  draft: HubRecord;
  // The record in force; none for the first one.
  current?: HubRecord;
  // Signs and sends the draft; a failure gives the words to show.
  onConfirm: () => Promise<string | undefined>;
  onLater: () => void;
  // Shown in place (the gallery) instead of floating over the window.
  inline?: boolean;
  // Other floating requests wait behind this one. Pass zero too, to reserve the counter's line.
  moreWaiting?: number;
}) {
  const [state, setState] = useState<'idle' | 'busy'>('idle');
  const [failed, setFailed] = useState<string>();
  const busyRef = useRef(false);
  const gen = useRef(0);
  const key = `${String(draft.epoch ?? 0)}-${String(draft.serial ?? 0)}`;
  useEffect(() => {
    gen.current += 1;
    busyRef.current = false;
    setState('idle');
    setFailed(undefined);
    return () => {
      gen.current += 1;
      busyRef.current = false;
    };
  }, [key]);
  // The CA fingerprint is what tells every machine which hub to follow: one that is not a SHA-256 in hex is shown as it came and is
  // never signed. A new CA, or a new epoch (a new chain of records), is said plainly before the owner confirms.
  const fingerprint = caFingerprintText(draft.caFingerprint);
  const caChanged = !!current && (current.caFingerprint ?? '') !== (draft.caFingerprint ?? '');
  const epochChanged = !!current && String(current.epoch ?? 0) !== String(draft.epoch ?? 0);
  const confirm = async () => {
    if (!fingerprint) { setFailed('hub-record-failed-fingerprint'); return; }
    if (busyRef.current) return;
    busyRef.current = true;
    const mine = gen.current;
    setState('busy');
    setFailed(undefined);
    try {
      const next = await onConfirm();
      if (gen.current === mine) setFailed(next);
    } catch {
      if (gen.current === mine) setFailed('hub-record-failed');
    } finally {
      if (gen.current === mine) {
        busyRef.current = false;
        setState('idle');
      }
    }
  };
  const addresses = draft.addresses ?? [];
  // ADR-0086 Amendment E: a list for automatic takeover the record in force carries comes into this one, and Confirm signs it again:
  // said plainly, with its end, so it is never carried unseen.
  const takeoverEnd = takeoverUntil(draft);
  return (
    <section role="dialog" aria-labelledby={`hub-record-${key}`}
      className={`${inline ? 'w-full max-w-[24rem] ' : 'fixed bottom-4 end-4 z-40 w-[min(24rem,calc(100vw-2rem))] '}grid gap-3 rounded-m border border-line bg-surface-1 p-4 shadow-card`}>
      <div className="flex items-start gap-2">
        <Icon name="globe" className="mt-0.5 size-4 text-accent" />
        <h2 id={`hub-record-${key}`} className="m-0 flex-1 text-sm font-semibold tracking-normal text-ink normal-case">{t('hub-record-title')}</h2>
      </div>
      <p className="m-0 text-[0.8125rem] text-muted">{t(current ? 'hub-record-why-changed' : 'hub-record-why-first')}</p>
      {caChanged && <p data-ca-changed className="m-0 text-[0.8125rem] font-semibold text-danger">{t('hub-record-ca-changed')}</p>}
      {epochChanged && <p data-epoch-changed className="m-0 text-[0.8125rem] text-danger">{t('hub-record-epoch-changed')}</p>}
      {takeoverEnd !== undefined && <p data-takeover-stays className="m-0 text-[0.8125rem] text-ink">{t('hub-record-takeover-stays', { when: when(takeoverEnd, Date.now()), count: (draft.takeoverMembers ?? []).length })}</p>}
      <dl className="m-0 grid gap-2">
        <div className="grid gap-0.5">
          <dt className="text-xs text-muted">{t('hub-record-name')}</dt>
          <dd className="m-0 text-[0.8125rem] text-ink">{visible(draft.hubName ?? '')}</dd>
        </div>
        <div className="grid gap-0.5">
          <dt className="text-xs text-muted">{t('hub-record-addresses', { count: addresses.length })}</dt>
          {addresses.map((a, i) => <dd key={i} className="m-0 break-all font-mono text-[0.8125rem] text-ink">{visible(a)}</dd>)}
        </div>
        <div className="grid gap-0.5">
          <dt className={`text-xs ${caChanged ? 'font-semibold text-danger' : 'text-muted'}`}>{t(caChanged ? 'hub-record-fingerprint-changed' : 'hub-record-fingerprint')}</dt>
          <dd className="m-0 break-all font-mono text-xs text-ink">{fingerprint ?? visible(draft.caFingerprint ?? '')}</dd>
          <dd className="m-0 text-xs text-muted">{t('hub-record-compare')}</dd>
        </div>
      </dl>
      {failed && <p role="alert" className="m-0 text-danger">{t(failed)}</p>}
      <div className="flex justify-end gap-2">
        <button type="button" className="button" disabled={state === 'busy'} onClick={onLater}>{t('hub-record-later')}</button>
        <button type="button" className="button button--primary" disabled={state === 'busy'} onClick={() => void confirm()}>{t('hub-record-confirm')}</button>
      </div>
      {moreWaiting !== undefined && <RequestWaiting count={moreWaiting} />}
    </section>
  );
}
