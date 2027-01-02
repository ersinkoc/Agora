// t-6183 (M7.3): a machine whose certificate ended while it was offline cannot connect until it joins again (`certEndedMs`, set only
// when the hub's word says so: net/certLapse.ts). The owner is shown the two commands that join it again under its own id: a code on the
// machine where Agora started, then `agora node enroll` with that code and `--id` on the machine. Its running node takes the new
// certificate at its next try, with no restart, and its agents and kept events stay (crates/agora/tests/cert_lifetime.rs). Anyone else
// only reads that the owner can.
import { getLanguage, t } from '../i18n';
import { Callout, CopyChip } from './kit';
import { visible } from '../net/hidden';
import { agoShort } from '../net/time';
import type { MachineModel } from '../net/view';

/** The short word for an offline machine in a list: "needs to join again" when it does, else "offline", with
 *  how long where a list gives `now` and the machine was heard of (t-19180). */
export const offlineWord = (m: Pick<MachineModel, 'certEndedMs'> & { lastSeenMs?: number }, now?: number) => m.certEndedMs !== undefined ? t('shell-machine-join-again')
  : now !== undefined && m.lastSeenMs ? t('shell-machine-offline-for', { time: agoShort(m.lastSeenMs, now) }) : t('shell-machine-offline');

export function JoinAgain({ m, owner, hub, now }: { m: Pick<MachineModel, 'id' | 'name' | 'certEndedMs' | 'certEndingMs'>; owner: boolean;
  /** The name of the machine that runs your Agora, when the window knows it (`hubLocal`). */
  hub?: string;
  /** t-6766: the window's clock, for a certificate that is about to end and has not renewed (`certEndingMs`): a calm notice while its end
   * is still to come, with the same two commands. Without it only an ended certificate shows. */
  now?: number }) {
  const ended = m.certEndedMs !== undefined;
  const ending = !ended && m.certEndingMs !== undefined && now !== undefined && m.certEndingMs > now;
  const at = ended ? m.certEndedMs : ending ? m.certEndingMs : undefined;
  if (at === undefined) return null;
  const date = new Intl.DateTimeFormat(getLanguage(), { dateStyle: 'medium' }).format(at);
  const host = typeof window !== 'undefined' && window.location?.host ? window.location.host : 'HUB:7443';
  return (
    <Callout tone={owner && ended ? 'needs' : 'info'} icon="machine" title={ended ? t('machine-join-again') : t('machine-cert-ending', { date })}>
      <p className="m-0">{ended ? t('machine-join-again-why', { date }) : t('machine-cert-ending-why')}</p>
      {owner
        ? <>
          <ol className="join-again__steps">
            <li><span>1 · {hub ? t('machine-join-again-step-code-on', { hub: visible(hub) }) : t('machine-join-again-step-code')}</span><CopyChip text="agora hub code" oneLine /></li>
            <li><span>2 · {t('machine-join-again-step-enroll', { name: visible(m.name) })}</span>
              <CopyChip text={`agora node enroll --hub wss://${host} --ca ca.pem --code XXXX-XXXX --id ${m.id}`} oneLine />
              <span className="text-xs text-muted">{t('fleet-empty-ca')}</span></li>
          </ol>
          <p className="m-0 text-xs text-muted">{t('machine-join-again-kept')}</p>
        </>
        : <p className="m-0">{t('machine-join-again-member')}</p>}
    </Callout>
  );
}
