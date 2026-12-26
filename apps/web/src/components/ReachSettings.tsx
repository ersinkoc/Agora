import { lazy, Suspense, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { t } from '../i18n';
import type { Reach } from '../net/hubReach';
import { remoteAccessErrorKey } from '../net/remoteAccess';
import { answerLost } from '../net/requestKey';
import { visible } from '../net/view';
import { Button } from './kit';
import { SettingsBlock, SettingsCard } from './SettingsCard';
import type { SendProxy } from './ReachProxy';

const QrAddress = lazy(() => import('./QrAddress'));
// ADR-0067 Amendment B: the public-name form, with its own words, only where the machine takes it from the window.
const ReachProxy = lazy(() => import('./ReachProxy'));

/** What a signed turn on or off came back with (`RemoteAccessResult`): the machine's own refusal and its one parameter, or the address. */
export interface AccessResult { address?: string | null; refusal?: string | null; refusalParam?: string | null }
/** How long the hub reuses its reach answer (`REACH_TTL`): the card reads again after it. */
const REACH_REUSE_MS = 11_000;

// ADR-0067 Amendment A, A2: for the owner: how this Agora can be reached from outside the machine. A3: where the machine takes it
// (`reach.fromWindow`), a button turns Tailscale access on or off, signed by this device.
// t-13635: `linkLive` false: this window's connection to your Agora is away. A change never sent then says so; one whose answer was lost
// says it may have happened, and the card is read again once the connection is back.
export function ReachSettings({ load, address, toggle, sendProxy, linkLive = true }: { load: () => Promise<Reach | undefined>; address?: string; toggle?: (on: boolean) => Promise<AccessResult>; sendProxy?: SendProxy; linkLive?: boolean }) {
  const [reach, setReach] = useState<Reach>();
  const [failed, setFailed] = useState(false);
  const [busy, setBusy] = useState(false);
  const busyRef = useRef(false);
  const genRef = useRef(0);
  const mountedRef = useRef(true);
  const hasToggle = !!toggle;
  useEffect(() => {
    mountedRef.current = true;
    return () => { mountedRef.current = false; genRef.current++; busyRef.current = false; };
  }, []);
  const [said, setSaid] = useState<{ error: boolean; text: string }>();
  // What the last change did, until the hub's reused answer catches up.
  const [now, setNow] = useState<boolean>();
  const [again, setAgain] = useState(0);
  // The connection as it is now, read after an answer (it may have gone since the press); its return reads the card again.
  const liveNow = useRef(linkLive);
  useLayoutEffect(() => {
    const back = linkLive && !liveNow.current;
    liveNow.current = linkLive;
    if (back) setAgain((n) => n + 1);
  }, [linkLive]);
  useEffect(() => {
    genRef.current++;
    busyRef.current = false;
    setBusy(false);
    setSaid(undefined);
    setNow(undefined);
  }, [hasToggle]);
  // After a lost answer the state is not known until the card is read again, and the hub gives the same answer again for a while
  // (REACH_REUSE_MS): `freshFrom` is when a read starts to count. Before a read started then answers, no on or off is offered.
  const [freshFrom, setFreshFrom] = useState<number>();
  useEffect(() => {
    let live = true;
    const started = Date.now();
    void load().then((r) => {
      if (!live) return;
      setReach(r); setFailed(!r);
      if (r) setFreshFrom((from) => (from !== undefined && started >= from ? undefined : from));
    }, () => { if (live) setFailed(true); });
    return () => { live = false; };
  }, [load, again]);
  useEffect(() => {
    if (freshFrom === undefined) return undefined;
    const id = setTimeout(() => setAgain((n) => n + 1), Math.max(0, freshFrom - Date.now()));
    return () => clearTimeout(id);
  }, [freshFrom]);
  const unknown = freshFrom !== undefined;
  useEffect(() => {
    if (now === undefined) return undefined;
    const id = setTimeout(() => { setNow(undefined); setAgain((n) => n + 1); }, REACH_REUSE_MS);
    return () => clearTimeout(id);
  }, [now]);
  const change = async (on: boolean) => {
    if (!toggle || busyRef.current) return;
    busyRef.current = true;
    const gen = ++genRef.current;
    setBusy(true); setSaid(undefined);
    try {
      const r = await toggle(on);
      if (!mountedRef.current || genRef.current !== gen) return;
      if (r.refusal) setSaid({ error: true, text: t(remoteAccessErrorKey(r.refusal), { port: r.refusalParam ?? '' }) });
      else { setNow(on); setSaid({ error: false, text: on ? t('reach-access-done-on', { address: visible(r.address ?? '') }) : t('reach-access-done-off') }); }
    } catch (e) {
      if (!mountedRef.current || genRef.current !== gen) return;
      const err = e as { code?: string; params?: Record<string, string>; unanswered?: boolean };
      if (answerLost(err)) {
        setNow(undefined);
        setFreshFrom(Date.now() + REACH_REUSE_MS);
        setSaid({ error: false, text: t(liveNow.current ? 'reach-access-lost-soon' : 'reach-access-lost') });
      } else if (err.code === 'node.offline' && !liveNow.current) setSaid({ error: true, text: t('reach-access-err-away') });
      else setSaid({ error: true, text: t(remoteAccessErrorKey(err.code, err.params?.rule)) });
    } finally {
      if (genRef.current === gen) {
        busyRef.current = false;
        if (mountedRef.current) setBusy(false);
      }
    }
  };
  const canToggle = reach?.fromWindow && !!toggle;
  // While this window is not connected the button is not offered: it could not be sent, and the card shows how it was before.
  const offered = canToggle && linkLive && !unknown;
  const isOn = now ?? !!reach?.serve;
  const ts = reach?.tailscale;
  const rows: [string, string, boolean?][] = reach ? [
    [t('reach-password'), t(reach.passwordSet ? 'reach-password-set' : 'reach-password-not-set')],
    [t('reach-listen'), reach.listen ? `${reach.listen.addr} · ${t(reach.listen.beyondLoopback ? 'reach-listen-beyond' : 'reach-listen-local')}` : t('reach-listen-none')],
    [t('reach-tailscale'), ts?.state === 'ok' ? t('reach-tailscale-ok', { name: visible(ts.name) }) : t(`reach-tailscale-${ts?.state ?? 'error'}`)],
    [t('reach-serve'), reach.serve ? `${visible(reach.serve.name)}:${reach.serve.port}` : t('reach-serve-none')],
    ...(reach.foreignServe ? [[t('reach-foreign'), t('reach-foreign-text'), true] as [string, string, boolean]] : []),
    ...(reach.funnel ? [[t('reach-funnel'), t('reach-funnel-text'), true] as [string, string, boolean]] : []),
    [t('reach-proxy'), reach.proxy.state === 'on' ? reach.proxy.hosts.map(visible).join(', ') : t(`reach-proxy-${reach.proxy.state}`)],
    ...(reach.names.length ? [[t('reach-names'), reach.names.map(visible).join(', ')] as [string, string]] : []),
  ] : [];
  return (
    <SettingsCard id="reach" icon="globe" title={t('reach-title')} description={t(canToggle ? 'reach-desc-toggle' : 'reach-desc')}>
      {failed && !reach && <SettingsBlock><p role="alert" className="set-item__alert">{t('reach-load-failed')}</p></SettingsBlock>}
      {reach && (
        <ul className="set-list" data-reach>
          {rows.map(([label, value, warn]) => (
            <li key={label} className="set-item">
              <span className="set-item__main">
                <span className="set-item__name">{label}</span>
                <span className={warn ? 'set-item__meta text-danger' : 'set-item__meta'}><bdi>{value}</bdi></span>
              </span>
            </li>
          ))}
        </ul>
      )}
      {reach && address && (
        <div className="set-item" data-reach-open>
          <Suspense fallback={null}><QrAddress address={address} label={t('reach-qr-label', { address: visible(address) })} /></Suspense>
          <span className="set-item__main">
            <span className="set-item__name">{t('reach-qr')}</span>
            <span className="set-item__meta mono"><bdi>{visible(address)}</bdi></span>
          </span>
        </div>
      )}
      {canToggle && (
        <div className="set-item" data-reach-access>
          <span className="set-item__main">
            <span className="set-item__meta">{t('reach-access-hint')}</span>
            {said && <span role={said.error ? 'alert' : 'status'} className={said.error ? 'set-item__meta text-danger' : 'set-item__meta'}>{said.text}</span>}
            {!linkLive && !said && <span role="status" className="set-item__meta" data-reach-away>{t('reach-access-away')}</span>}
          </span>
          {offered && <span className="set-item__end">
            <Button variant={isOn ? 'danger-ghost' : 'primary'} size="sm" disabled={busy} onClick={() => void change(!isOn)}>{t(isOn ? 'reach-access-turn-off' : 'reach-access-turn-on')}</Button>
          </span>}
        </div>
      )}
      {/* Without the machine's yes (`proxyFromWindow`) or a signing device the card only says the commands, and sends nothing. */}
      {reach && <Suspense fallback={null}><ReachProxy proxy={reach.proxy} listen={reach.listen} send={reach.proxyFromWindow ? sendProxy : undefined} reload={() => setFreshFrom(Date.now() + REACH_REUSE_MS)} linkLive={linkLive} /></Suspense>}
      <SettingsBlock><p className="set-item__meta m-0">{t('reach-https-note')}</p></SettingsBlock>
    </SettingsCard>
  );
}
