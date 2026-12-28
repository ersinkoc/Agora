// t-6188: the Clipboard tab of the right sidebar (and its phone page). It lists the copies made in this window, newest first, and pastes
// one with a click into the terminal or agent draft the person used last, through that pane's own paste (bracketed paste and the
// multi-line check). This window's copies are kept in memory only (net/copyHistory.ts). Step 4: once this device is enrolled in the
// shared clipboard (ADR-0164), its copies also go, sealed, to the person's other devices (on by default, never a secret-looking one on
// its own), and theirs are listed under "From your other devices", asked again every 10 seconds while the tab is shown
// (net/sharedClipboard.ts).
import { useEffect, useRef, useState, useSyncExternalStore } from 'react';
import { t } from '../i18n';
import { writeClipboardText } from '../net/clipboard';
import { pasteTargets, subscribeTargets, targetsVersion, type PasteTarget } from '../net/clipboardTarget';
import { copyHistory, type CopyHistory, type CopyItem } from '../net/copyHistory';
import { visible } from '../net/hidden';
import { visibleText } from '../net/untrustedText';
import { looksSecret } from '../net/secretText';
import { sharedClipboard, type SharedClipboard, type SharedEntry, type SharedState } from '../net/sharedClipboard';
import { ago } from '../net/time';
import { Menu, type MenuItem } from '../layout/Menu';
import { Button, Toggle } from './kit';
import { EmptyState } from './EmptyState';
import { Icon } from './Icon';

// What a row said last (pasted, refused, copied, sent), by row: one short line under it.
type Said = { row: string; key: string; name?: string };

const MASK = '••••••••••••';
export const SHARED_POLL_MS = 10_000;

/** What the tab uses of the shared clipboard (the gallery gives a fixed one). */
export type SharedView = Pick<SharedClipboard, 'subscribe' | 'state' | 'refresh' | 'share' | 'setSend' | 'take' | 'hide' | 'expire' | 'open'>;

// One row: its text (a shared item's is its preview until taken), where it came from, and how to get the whole text.
interface Row {
  readonly key: string;
  readonly preview: string;
  readonly at: number;
  readonly where: string;
  readonly secret: boolean;
  /** An item of the shared clipboard: copying it here marks the copy as one not to send back. */
  readonly remote: boolean;
  readonly sent?: boolean;
  readonly text: () => Promise<string | undefined>;
  readonly remove: () => void;
  /** ADR-0164 Amendment B: an item of the shared clipboard a hub without per-item remove keeps: Remove hides it in this window only. */
  readonly removesHereOnly?: boolean;
  readonly send?: () => void;
}

// `store`, `shared` and `fixedTargets` are for the gallery: its own, so it shows the tab without touching the window's.
export function ClipboardPanel({ now = Date.now(), store = copyHistory, shared = sharedClipboard, fixedTargets }: {
  now?: number; store?: CopyHistory; shared?: SharedView; fixedTargets?: readonly PasteTarget[];
}) {
  const history = useSyncExternalStore(store.subscribe, store.state, store.state);
  const net = useSyncExternalStore(shared.subscribe, shared.state, shared.state);
  useSyncExternalStore(subscribeTargets, targetsVersion, targetsVersion);
  const targets = fixedTargets ?? pasteTargets();
  const [said, setSaid] = useState<Said>();
  const mounted = useRef(true);
  const sendingIds = useRef(new Set<string>());
  useEffect(() => {
    mounted.current = true;
    const active = sendingIds.current;
    return () => { mounted.current = false; active.clear(); };
  }, []);
  const on = net.status !== 'off';
  // While the tab is shown: ask the hub now and every 10 s, not while the window is hidden.
  useEffect(() => {
    if (!on) return;
    const hidden = () => typeof document !== 'undefined' && document.visibilityState === 'hidden';
    const tick = () => { shared.expire(); if (!hidden()) void shared.refresh(); };
    tick();
    const timer = window.setInterval(tick, SHARED_POLL_MS);
    const shown = () => { if (!hidden()) void shared.refresh(); };
    document.addEventListener('visibilitychange', shown);
    return () => { window.clearInterval(timer); document.removeEventListener('visibilitychange', shown); };
  }, [on, shared]);

  const sendOne = (item: CopyItem) => {
    const row = `c:${item.id}`;
    if (sendingIds.current.has(row)) return;
    sendingIds.current.add(row);
    void shared.share(item.text, item).then(
      (result) => {
        if (!mounted.current) return;
        setSaid({ row, key: result === 'sent' ? 'clipboard-sent-now' : result === 'too-large' ? 'clipboard-send-large' : 'clipboard-send-failed' });
      },
      () => {
        if (!mounted.current) return;
        setSaid({ row, key: 'clipboard-send-failed' });
      },
    ).finally(() => {
      sendingIds.current.delete(row);
    });
  };
  const local = history.items.map((item): Row => ({
    key: `c:${item.id}`, preview: item.text, at: item.at, secret: item.secret, remote: false,
    where: [item.machine && visible(item.machine), item.source ? visible(item.source) : t(item.shared ? 'clipboard-from-devices' : 'clipboard-from-window')]
      .filter(Boolean).join(' · '),
    sent: net.sent.has(item.text),
    text: () => Promise.resolve(item.text),
    remove: () => store.remove(item.id),
    ...(net.status === 'ready' && !item.shared && !net.sent.has(item.text) ? { send: () => sendOne(item) } : {}),
  }));
  const remote = net.entries.map((entry): Row => ({
    key: `s:${entry.id}`, preview: entry.preview, at: entry.at, secret: looksSecret(entry.preview), remote: true,
    where: sourceOf(entry),
    text: () => shared.take(entry),
    remove: () => shared.hide(entry.id),
    removesHereOnly: !net.removes,
  }));
  const row = (r: Row) => <ClipboardRow key={r.key} row={r} now={now} targets={targets} said={said?.row === r.key ? said : undefined} say={setSaid} />;
  return <div className="clipboard-panel grid gap-3">
    <div className="grid gap-2">
      <div className="flex min-w-0 items-center gap-2">
        <Toggle checked={history.keep} labelledBy="clipboard-keep" onChange={(keep) => { store.setKeep(keep); setSaid(undefined); }} />
        <span id="clipboard-keep" className="min-w-0 flex-1 text-sm">{t('clipboard-keep')}</span>
        {history.items.length > 0 && <Button size="sm" variant="ghost" className="flex-none" onClick={() => { store.clear(); setSaid(undefined); }}>{t('clipboard-clear')}</Button>}
      </div>
      <SharedLine state={net} shared={shared} />
    </div>
    {local.length === 0 && remote.length === 0
      ? <EmptyState icon="copy" title={t(history.keep ? 'clipboard-empty-title' : 'clipboard-off-title')} hint={t(history.keep ? 'clipboard-empty-hint' : 'clipboard-off-hint')} />
      : <>
        {local.length > 0 && <ul className="m-0 grid list-none gap-2 p-0" aria-label={t('clipboard-tab')}>{local.map(row)}</ul>}
        {remote.length > 0 && <section className="grid gap-2" aria-labelledby="clipboard-from-devices" data-clipboard-shared>
          <h3 id="clipboard-from-devices" className="m-0 text-xs font-medium text-muted">{t('clipboard-from-devices')}</h3>
          <ul className="m-0 grid list-none gap-2 p-0">{remote.map(row)}</ul>
        </section>}
      </>}
  </div>;
}

function sourceOf(entry: SharedEntry): string {
  const source = entry.source;
  const parts = [source?.machine && visible(source.machine), source?.agent && visible(source.agent)].filter(Boolean);
  if (parts.length) return parts.join(' · ');
  return source?.device ? visible(source.device) : t('clipboard-other-device');
}

// The shared clipboard's one line under the history switch: the send switch once ready, else what is missing and the button for it.
function SharedLine({ state, shared }: { state: SharedState; shared: SharedView }) {
  if (state.status === 'off') return null;
  if (state.status === 'ready') return <div className="flex min-w-0 items-start gap-2" data-clipboard-send>
    <Toggle checked={state.send} labelledBy="clipboard-send" onChange={(send) => shared.setSend(send)} />
    <span className="min-w-0 flex-1 text-sm"><span id="clipboard-send">{t('clipboard-send')}</span>
      {state.send && <span className="block text-xs text-muted">{t('clipboard-send-hint')}</span>}</span>
  </div>;
  if (state.status === 'failed') return <p className="m-0 text-xs text-muted" role="status" data-clipboard-shared-line="failed">{t('clipboard-failed-line')}</p>;
  const [line, button] = state.status === 'setup' ? ['clipboard-setup-line', 'clipboard-setup']
    : state.status === 'waiting' ? ['clipboard-waiting-line', 'clipboard-open'] : ['clipboard-check-line', 'clipboard-check'];
  return <div className="flex min-w-0 items-center gap-2 rounded-s border border-edge bg-surface-0 p-2" data-clipboard-shared-line={state.status}>
    <p className="m-0 min-w-0 flex-1 text-xs">{t(line)}</p>
    <Button size="sm" className="flex-none" onClick={() => shared.open()}>{t(button)}</Button>
  </div>;
}

function ClipboardRow({ row, now, targets, said, say }: { row: Row; now: number; targets: readonly PasteTarget[]; said?: Said; say: (said: Said | undefined) => void }) {
  const [shown, setShown] = useState(false);
  const [busy, setBusy] = useState(false);
  const mounted = useRef(true);
  const busyRef = useRef(false);
  useEffect(() => {
    mounted.current = true;
    return () => { mounted.current = false; busyRef.current = false; };
  }, []);
  // The terminal or draft the person used last; with none focused yet, the only one on screen.
  const target = targets.find((x) => x.last) ?? (targets.length === 1 ? targets[0] : undefined);
  const name = (x: PasteTarget) => visible(x.label);
  const paste = (x: PasteTarget) => {
    if (busyRef.current) return;
    busyRef.current = true;
    setBusy(true);
    void row.text().then((text) => {
      if (!mounted.current) return;
      if (text === undefined) { say({ row: row.key, key: 'clipboard-take-failed' }); return; }
      // A refusal can come at once (the pane said no) or later (the machine did not take the bytes): it is the last word either way.
      let refused = false;
      const taken = x.paste(text, () => { refused = true; if (mounted.current) say({ row: row.key, key: 'clipboard-paste-refused', name: name(x) }); });
      if (!refused) say(taken ? { row: row.key, key: 'clipboard-pasted', name: name(x) } : { row: row.key, key: 'clipboard-paste-gone', name: name(x) });
    }, () => {
      if (mounted.current) say({ row: row.key, key: 'clipboard-take-failed' });
    }).finally(() => {
      busyRef.current = false;
      if (mounted.current) setBusy(false);
    });
  };
  const copyHere = () => {
    if (busyRef.current) return;
    busyRef.current = true;
    setBusy(true);
    void row.text().then((text) => {
      if (!mounted.current) return;
      if (text === undefined) { say({ row: row.key, key: 'clipboard-take-failed' }); return; }
      // A shared item copied here joins this window's list, marked as one that came from the other devices (never sent back).
      return writeClipboardText(text, row.remote ? { shared: true } : { record: false })
        .then(() => { if (mounted.current) say({ row: row.key, key: 'clipboard-copied' }); },
          () => { if (mounted.current) say({ row: row.key, key: 'clipboard-copy-failed' }); });
    }, () => {
      if (mounted.current) say({ row: row.key, key: 'clipboard-take-failed' });
    }).finally(() => {
      busyRef.current = false;
      if (mounted.current) setBusy(false);
    });
  };
  const lines = row.preview.split('\n').length;
  const masked = row.secret && !shown;
  const menu = (): MenuItem[] => [
    ...targets.filter((x) => x !== target).map((x): MenuItem => ({ label: t('clipboard-paste-into', { name: name(x) }), hint: x.machine && visible(x.machine), icon: x.kind === 'terminal' ? 'terminal' : 'chat', run: () => paste(x) })),
    { label: t('clipboard-copy-here'), icon: 'copy', divider: targets.length > (target ? 1 : 0), run: copyHere },
    ...(row.send ? [{ label: t('clipboard-send-one'), icon: 'upload', run: row.send } satisfies MenuItem] : []),
    { label: t(row.removesHereOnly ? 'clipboard-remove-here' : 'clipboard-remove'), icon: 'close', danger: true, run: () => { row.remove(); say(undefined); } },
  ];
  return <li className="clipboard-row grid gap-1.5 rounded-s border border-edge bg-surface-0 p-2" data-clipboard-item={row.key}>
    <div className="clipboard-row__text line-clamp-2 whitespace-pre-wrap break-words font-mono text-xs" dir="auto" tabIndex={row.secret ? 0 : undefined}
      onMouseEnter={() => setShown(true)} onMouseLeave={() => setShown(false)} onFocus={() => setShown(true)} onBlur={() => setShown(false)}
      aria-label={masked ? t('clipboard-secret-masked') : undefined} title={masked ? t('clipboard-secret-masked') : undefined} data-masked={masked || undefined}>
      {masked ? MASK : visibleText(row.preview)}
    </div>
    <div className="flex min-w-0 items-center gap-2 text-xs text-muted">
      <span className="min-w-0 flex-1 truncate" title={row.where}>{row.where}</span>
      {row.sent && <span className="flex-none" data-clipboard-sent>{t('clipboard-sent')}</span>}
      {lines > 2 && <span className="flex-none">{t('clipboard-lines', { count: lines })}</span>}
      <time className="flex-none" dateTime={new Date(row.at).toISOString()}>{ago(row.at, now, 'short')}</time>
    </div>
    <div className="flex min-w-0 items-center gap-1">
      <Button size="sm" className="min-w-0 flex-1" data-clipboard-paste="" disabled={!target || busy} title={target ? undefined : t('clipboard-no-target')}
        onClick={() => { if (target) paste(target); }}>
        <span className="truncate">{target ? t('clipboard-paste-into', { name: name(target) }) : t('clipboard-no-target')}</span>
      </Button>
      <Menu label={t('clipboard-more')} items={menu} className="ide-iconbtn size-7 flex-none"><Icon name="more" className="size-3.5" /></Menu>
    </div>
    {said && <p role="status" className="m-0 text-xs text-muted">{t(said.key, said.name ? { name: said.name } : undefined)}</p>}
  </li>;
}
