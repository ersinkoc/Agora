// ADR-0067 Amendment B (t-15510): the public name of a proxy in front of your Agora, on the way-in card. Loaded only where the machine that
// runs your Agora takes this change from the window (`reach.proxyFromWindow`), with its own words (reachProxyWords). Each press signs the
// change anew, with exactly the name and header shown; a record set on that machine with more than one name stays the command line's.
import { useEffect, useId, useRef, useState } from 'react';
import './reachProxyWords';
import { t } from '../i18n';
import type { agora } from '../gen/agora';
import type { Device } from '../net/approval';
import type { Reach } from '../net/hubReach';
import { checkedHeader, checkedHost, remoteProxyErrorKey, signRemoteProxy } from '../net/remoteProxy';
import { answerLost } from '../net/requestKey';
import { tunnelLines } from '../net/tunnelLines';
import { visible } from '../net/view';
import { Icon } from './Icon';
import { Button, CopyChip } from './kit';

/** What a signed change came back with (`RemoteProxyResult`): the machine's own refusal and its one parameter, or none. */
export interface ProxyResult { refusal?: string | null; refusalParam?: string | null }
/** Sends a change that `build` signs for the machine that runs your Agora. */
export type SendProxy = (build: (device: Device, nodeId: string) => Promise<agora.v1.IRemoteProxy>) => Promise<ProxyResult>;

// A sentence whose commands are in backticks (the locale's): each command as code, the rest as text (as ProjectGitHub's CommandLine).
function Commands({ text }: { text: string }) {
  // One element: `.set-item__meta` puts a dot between its children.
  return <span>{text.split(/(`[^`\n]+`)/).map((part, i) => part.length > 2 && part.startsWith('`') && part.endsWith('`')
    ? <code key={i} className="rounded-xs bg-surface-2 px-1 py-px font-mono text-[0.92em]">{part.slice(1, -1)}</code>
    : part)}</span>;
}

// What `cloudflared` on that machine needs for this name, folded: most people never use it.
function Tunnel({ host, listen }: { host: string; listen: Reach['listen'] }) {
  const lines = tunnelLines(host, listen);
  if (!lines) return null;
  return (
    <details className="group min-w-0 basis-full" data-reach-tunnel>
      <summary className="flex w-fit cursor-pointer list-none items-center gap-1 rounded-xs text-caption text-muted hover:text-ink pointer-coarse:min-h-11 max-[699px]:min-h-11 [&::-webkit-details-marker]:hidden">
        <Icon name="chevron" className="size-3.5 transition-transform group-open:rotate-90 rtl:rotate-180 motion-reduce:transition-none" />{t('reach-proxy-tunnel')}
      </summary>
      <div className="mt-2 grid min-w-0 gap-2">
        <span className="set-item__meta"><Commands text={t('reach-proxy-tunnel-hint')} /></span>
        <CopyChip oneLine text={lines} label={t('reach-proxy-tunnel')} />
      </div>
    </details>
  );
}

export default function ReachProxy({ proxy, listen, send, reload, linkLive }: { proxy: Reach['proxy']; listen?: Reach['listen']; send?: SendProxy; reload: () => void; linkLive: boolean }) {
  const id = useId();
  const [host, setHost] = useState('');
  const [header, setHeader] = useState('');
  const [ack, setAck] = useState(false);
  const [busy, setBusy] = useState(false);
  const busyRef = useRef(false);
  const [said, setSaid] = useState<{ error: boolean; text: string }>();
  // After a change, or an answer that was lost, the card reads again; until its answer differs, no control is offered on the old state.
  const shown = `${proxy.state} ${proxy.hosts.join(' ')} ${proxy.header}`;
  const [stale, setStale] = useState<string>();
  const waiting = stale === shown;
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  useEffect(() => () => clearTimeout(timer.current), []);
  // The card's read again comes after the hub's reuse (11 s): past it the controls come back even when the answer is the same.
  const again = () => { setStale(shown); reload(); clearTimeout(timer.current); timer.current = setTimeout(() => setStale(undefined), 13_000); };
  // One name with its header, as the window would have set it: the only record the window takes back.
  const own = proxy.state === 'on' && proxy.hosts.length === 1 && !!proxy.header ? { host: proxy.hosts[0] as string, header: proxy.header } : undefined;
  const name = checkedHost(host);
  const head = checkedHeader(header);
  const change = async (on: boolean, h: string, hd: string) => {
    if (busyRef.current || !send) return;
    busyRef.current = true;
    setBusy(true); setSaid(undefined);
    try {
      const r = await send((device, nodeId) => signRemoteProxy(device, nodeId, on, hd, h));
      if (r.refusal === 'remote.proxy_present') { setSaid({ error: false, text: t('reach-proxy-set') }); again(); }
      else if (r.refusal) setSaid({ error: true, text: t(remoteProxyErrorKey(r.refusal), { host: visible(r.refusalParam ?? ''), header: visible(r.refusalParam ?? '') }) });
      else { setSaid({ error: false, text: on ? t('reach-proxy-done-on', { host: visible(h) }) : t('reach-proxy-done-off') }); setAck(false); again(); }
    } catch (e) {
      const err = e as { code?: string; params?: Record<string, string>; unanswered?: boolean };
      if (answerLost(err)) { setSaid({ error: false, text: t('reach-proxy-lost') }); again(); }
      else setSaid({ error: true, text: t(remoteProxyErrorKey(err.code, err.params?.rule)) });
    } finally {
      busyRef.current = false;
      setBusy(false);
    }
  };
  if (!send) return <div className="set-item" data-reach-proxy="none"><span className="set-item__main"><span className="set-item__meta"><Commands text={t('reach-proxy-cli-only')} /></span></span></div>;
  const words = said && <span role={said.error ? 'alert' : 'status'} className={said.error ? 'set-item__meta text-danger' : 'set-item__meta'}><Commands text={said.text} /></span>;
  if (proxy.state === 'damaged' || (proxy.state === 'on' && !own)) {
    return <div className="set-item" data-reach-proxy="cli"><span className="set-item__main"><span className="set-item__meta"><Commands text={t('reach-proxy-cli')} /></span>{words}</span></div>;
  }
  if (own) {
    return (
      <div className="set-item" data-reach-proxy="on">
        <span className="set-item__main"><span className="set-item__meta">{t('reach-proxy-hint')}</span>{words}</span>
        {linkLive && !waiting && <span className="set-item__end">
          <Button variant="danger-ghost" size="sm" disabled={busy} onClick={() => void change(false, own.host, own.header)}>{t('reach-proxy-turn-off', { host: visible(own.host) })}</Button>
        </span>}
        <Tunnel host={own.host} listen={listen} />
      </div>
    );
  }
  const bad = host.trim() !== '' && !name ? t('reach-proxy-err-host', { host: visible(host.trim()) })
    : header.trim() !== '' && !head ? t('reach-proxy-err-header', { header: visible(header.trim()) }) : undefined;
  return (
    <div className="set-item grid gap-2" data-reach-proxy="off">
      <span className="set-item__meta">{t('reach-proxy-hint')}</span>
      <label className="grid gap-1" htmlFor={`${id}-host`}><span className="set-item__name">{t('reach-proxy-host')}</span>
        <input id={`${id}-host`} className="min-h-11 font-mono text-body" dir="ltr" autoComplete="off" spellCheck={false} value={host} disabled={busy} onChange={(e) => setHost(e.target.value)} placeholder="agora.example.com" /></label>
      <label className="grid gap-1" htmlFor={`${id}-header`}><span className="set-item__name">{t('reach-proxy-header')}</span>
        <input id={`${id}-header`} className="min-h-11 font-mono text-body" dir="ltr" autoComplete="off" spellCheck={false} value={header} disabled={busy} onChange={(e) => setHeader(e.target.value)} placeholder="cf-connecting-ip" /></label>
      {bad && <span role="alert" className="set-item__meta text-danger">{bad}</span>}
      {name && <Tunnel host={name} listen={listen} />}
      <p className="set-item__meta m-0" data-reach-proxy-warning>{t('reach-proxy-warning')}</p>
      <label className="flex items-center gap-2"><input type="checkbox" checked={ack} disabled={busy} onChange={(e) => setAck(e.target.checked)} /><span>{t('reach-proxy-ack')}</span></label>
      {words}
      {linkLive && !waiting && <span>
        <Button variant="primary" size="sm" disabled={busy || !name || !head || !ack} onClick={() => name && head && void change(true, name, head)}>{t('reach-proxy-turn-on')}</Button>
      </span>}
    </div>
  );
}
