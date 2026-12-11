// t-6188: the Clipboard tab of the right sidebar (and its phone page). It lists the copies made in this window, newest first, and pastes
// one with a click into the terminal or agent draft the person used last, through that pane's own paste (bracketed paste and the
// multi-line check). Nothing here leaves the window: the copies are kept in memory only (net/copyHistory.ts).
import { useState, useSyncExternalStore } from 'react';
import { t } from '../i18n';
import { writeClipboardText } from '../net/clipboard';
import { pasteTargets, subscribeTargets, targetsVersion, type PasteTarget } from '../net/clipboardTarget';
import { copyHistory, type CopyHistory, type CopyItem } from '../net/copyHistory';
import { visible } from '../net/hidden';
import { ago } from '../net/time';
import { Menu, type MenuItem } from '../layout/Menu';
import { Button, Toggle } from './kit';
import { EmptyState } from './EmptyState';
import { Icon } from './Icon';

// What a row said last (pasted, refused, copied), by row: one short line under it.
type Said = { id: number; key: string; name?: string };

const MASK = '••••••••••••';

// `store` and `fixedTargets` are for the gallery: a history and targets of its own, so it shows the tab without touching the window's.
export function ClipboardPanel({ now = Date.now(), store = copyHistory, fixedTargets }: { now?: number; store?: CopyHistory; fixedTargets?: readonly PasteTarget[] }) {
  const history = useSyncExternalStore(store.subscribe, store.state, store.state);
  useSyncExternalStore(subscribeTargets, targetsVersion, targetsVersion);
  const targets = fixedTargets ?? pasteTargets();
  const [said, setSaid] = useState<Said>();
  return <div className="clipboard-panel grid gap-3">
    <div className="flex min-w-0 items-center gap-2">
      <Toggle checked={history.keep} labelledBy="clipboard-keep" onChange={(keep) => { store.setKeep(keep); setSaid(undefined); }} />
      <span id="clipboard-keep" className="min-w-0 flex-1 text-sm">{t('clipboard-keep')}</span>
      {history.items.length > 0 && <Button size="sm" variant="ghost" className="flex-none" onClick={() => { store.clear(); setSaid(undefined); }}>{t('clipboard-clear')}</Button>}
    </div>
    {history.items.length === 0
      ? <EmptyState icon="copy" title={t(history.keep ? 'clipboard-empty-title' : 'clipboard-off-title')} hint={t(history.keep ? 'clipboard-empty-hint' : 'clipboard-off-hint')} />
      : <ul className="m-0 grid list-none gap-2 p-0" aria-label={t('clipboard-tab')}>
        {history.items.map((item) => <ClipboardRow key={item.id} item={item} now={now} targets={targets} said={said?.id === item.id ? said : undefined} say={setSaid} remove={() => store.remove(item.id)} />)}
      </ul>}
  </div>;
}

function ClipboardRow({ item, now, targets, said, say, remove }: { item: CopyItem; now: number; targets: readonly PasteTarget[]; said?: Said; say: (said: Said | undefined) => void; remove: () => void }) {
  const [shown, setShown] = useState(false);
  // The terminal or draft the person used last; with none focused yet, the only one on screen.
  const target = targets.find((x) => x.last) ?? (targets.length === 1 ? targets[0] : undefined);
  const name = (x: PasteTarget) => visible(x.label);
  const paste = (x: PasteTarget) => {
    // A refusal can come at once (the pane said no) or later (the machine did not take the bytes): it is the last word either way.
    let refused = false;
    const taken = x.paste(item.text, () => { refused = true; say({ id: item.id, key: 'clipboard-paste-refused', name: name(x) }); });
    if (!refused) say(taken ? { id: item.id, key: 'clipboard-pasted', name: name(x) } : { id: item.id, key: 'clipboard-paste-gone', name: name(x) });
  };
  const lines = item.text.split('\n').length;
  const masked = item.secret && !shown;
  const where = [item.machine && visible(item.machine), item.source ? visible(item.source) : t('clipboard-from-window')].filter(Boolean).join(' · ');
  const menu = (): MenuItem[] => [
    ...targets.filter((x) => x !== target).map((x): MenuItem => ({ label: t('clipboard-paste-into', { name: name(x) }), hint: x.machine && visible(x.machine), icon: x.kind === 'terminal' ? 'terminal' : 'chat', run: () => paste(x) })),
    { label: t('clipboard-copy-here'), icon: 'copy', divider: targets.length > (target ? 1 : 0), run: () => {
      void writeClipboardText(item.text, { record: false }).then(() => say({ id: item.id, key: 'clipboard-copied' }), () => say({ id: item.id, key: 'clipboard-copy-failed' }));
    } },
    { label: t('clipboard-remove'), icon: 'close', danger: true, run: () => { remove(); say(undefined); } },
  ];
  return <li className="clipboard-row grid gap-1.5 rounded-s border border-line p-2" data-clipboard-item={item.id}>
    <div className="clipboard-row__text line-clamp-2 whitespace-pre-wrap break-words font-mono text-xs" dir="auto" tabIndex={item.secret ? 0 : undefined}
      onMouseEnter={() => setShown(true)} onMouseLeave={() => setShown(false)} onFocus={() => setShown(true)} onBlur={() => setShown(false)}
      aria-label={masked ? t('clipboard-secret-masked') : undefined} title={masked ? t('clipboard-secret-masked') : undefined} data-masked={masked || undefined}>
      {masked ? MASK : item.text}
    </div>
    <div className="flex min-w-0 items-center gap-2 text-xs text-muted">
      <span className="min-w-0 flex-1 truncate" title={where}>{where}</span>
      {lines > 2 && <span className="flex-none">{t('clipboard-lines', { count: lines })}</span>}
      <time className="flex-none" dateTime={new Date(item.at).toISOString()}>{ago(item.at, now, 'short')}</time>
    </div>
    <div className="flex min-w-0 items-center gap-1">
      <Button size="sm" className="min-w-0 flex-1" data-clipboard-paste="" disabled={!target} title={target ? undefined : t('clipboard-no-target')}
        onClick={() => { if (target) paste(target); }}>
        <span className="truncate">{target ? t('clipboard-paste-into', { name: name(target) }) : t('clipboard-no-target')}</span>
      </Button>
      <Menu label={t('clipboard-more')} items={menu} className="ide-iconbtn size-7 flex-none"><Icon name="more" className="size-3.5" /></Menu>
    </div>
    {said && <p role="status" className="m-0 text-xs text-muted">{t(said.key, said.name ? { name: said.name } : undefined)}</p>}
  </li>;
}
