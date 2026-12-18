import { useEffect, useLayoutEffect, useMemo, useRef, useSyncExternalStore } from 'react';
import { Icon } from '../components/Icon';
import { t } from '../i18n';
import { pluginPanelId } from './package';
import { PluginMark, pluginMarkWords } from './PluginMark';
import { WINDOW_DIALOG, windowBusy } from './PluginFrame';
import { pluginPresentation, presentationOrder } from './presentation';
import type { LoadedPlugin } from './store';

const REQUEST_CARD = '.approval-req[data-density="card"], [data-review-card], .pair-card';
const DECISION = `${WINDOW_DIALOG}, ${REQUEST_CARD}`;
const includesDecision = (node: Node) => node instanceof Element && (node.matches(DECISION) || !!node.querySelector(DECISION));

export function noticeAvailability(doc: Document): 'unavailable' | 'busy' | undefined {
  if (doc.visibilityState !== 'visible' || !doc.hasFocus()) return 'unavailable';
  if (doc.activeElement?.closest('[data-plugin-notice-needs]') || windowBusy(doc)) return 'busy';
  for (const card of doc.querySelectorAll(REQUEST_CARD)) {
    if (card.getClientRects().length > 0) return 'busy';
  }
}

export function usePluginPresentation() {
  return useSyncExternalStore(pluginPresentation.subscribe, pluginPresentation.state, pluginPresentation.state);
}

export function PluginPresentation({ plugins, panes, openPane, narrow }: {
  plugins: readonly LoadedPlugin[];
  panes: readonly { id: string; panel: string }[];
  openPane: (id: string) => void;
  narrow: boolean;
}) {
  const { status, notice, order } = usePluginPresentation();
  const previous = useRef(new Map<string, LoadedPlugin['plugin']>());
  const eligible = useMemo(() => plugins.filter((p) => p.state === 'ready' && p.granted.some((c) => c === 'status.show' || c === 'notice.show')), [plugins]);
  const open = useMemo(() => eligible.flatMap((p) => {
    const pane = panes.find((candidate) => p.plugin.manifest.panels.some((decl) => candidate.panel === pluginPanelId(p.plugin.manifest.id, decl.id)));
    return pane ? [{ p, pane }] : [];
  }), [eligible, panes]);
  useLayoutEffect(() => {
    const current = new Map(eligible.map((p) => [p.plugin.manifest.id, p.plugin]));
    for (const [id, plugin] of previous.current) if (current.get(id) !== plugin) pluginPresentation.forgetOutput(id);
    previous.current = current;
    pluginPresentation.configure({
      allowed: new Set(current.keys()),
      statuses: new Set(open.filter(({ p }) => p.granted.includes('status.show')).map(({ p }) => p.plugin.manifest.id)),
      notices: new Set(open.filter(({ p }) => p.granted.includes('notice.show')).map(({ p }) => p.plugin.manifest.id)),
      availability: () => narrow ? 'unavailable' : noticeAvailability(document),
    });
  }, [eligible, open, narrow]);
  useLayoutEffect(() => () => pluginPresentation.configure(undefined), []);

  // Only watch the page while a notice is actually on it. The bridge checks admission before every new notice.
  useEffect(() => {
    if (!notice) return;
    const sync = pluginPresentation.sync;
    const observer = new MutationObserver((records) => {
      if (records.some((record) => record.type === 'attributes'
        ? includesDecision(record.target)
        : Array.from(record.addedNodes).some(includesDecision))) sync();
    });
    observer.observe(document.body, { childList: true, subtree: true, attributes: true, attributeFilter: ['open', 'role', 'hidden', 'aria-modal', 'data-density', 'data-review-card'] });
    document.addEventListener('visibilitychange', sync);
    document.addEventListener('focusin', sync);
    window.addEventListener('blur', sync);
    sync();
    return () => {
      observer.disconnect();
      document.removeEventListener('visibilitychange', sync);
      document.removeEventListener('focusin', sync);
      window.removeEventListener('blur', sync);
    };
  }, [notice]);

  if (narrow) return null;
  const segments = presentationOrder(open, order, ({ p }) => p.plugin.manifest.id)
    .filter(({ p }) => p.granted.includes('status.show') && status.has(p.plugin.manifest.id)).slice(0, 3);
  const issuer = notice && open.find(({ p }) => p.plugin.manifest.id === notice.id && p.granted.includes('notice.show'));
  return <>
    {segments.length > 0 && <div className="plugin-status-segments" data-plugin-status-segments="">
      {segments.map(({ p, pane }) => {
        const { id, name } = p.plugin.manifest;
        const segment = status.get(id)!;
        const label = `${name}: ${segment.text}`;
        return <button key={id} type="button" className="plugin-status-segment" title={label} aria-label={`${pluginMarkWords(p.dev)}: ${label}`}
          data-plugin-status={id} data-plugin-tone={segment.tone} onClick={() => openPane(pane.id)}>
          <PluginMark dev={p.dev} compact />
          {segment.icon && <Icon name={segment.icon} className="size-3 shrink-0" />}
          <bdi className="truncate">{segment.text}</bdi>
        </button>;
      })}
    </div>}
    {notice && issuer && <div className="plugin-notice-strip" data-plugin-notice={notice.id} title={`${issuer.p.plugin.manifest.name}: ${notice.text}`}>
      <div role="status" aria-live="polite" aria-label={`${issuer.p.plugin.manifest.name}: ${notice.text}`} className="flex min-w-0 items-start gap-2">
        <PluginMark dev={issuer.p.dev} />
        {notice.icon && <Icon name={notice.icon} className="size-4 shrink-0" />}
        <span className="min-w-0 break-words"><bdi className="font-medium">{issuer.p.plugin.manifest.name}</bdi>{': '}<bdi>{notice.text}</bdi></span>
      </div>
      <div className="flex flex-wrap justify-end gap-1">
        <button type="button" className="kit-btn kit-btn--ghost kit-btn--sm" onClick={() => { openPane(issuer.pane.id); pluginPresentation.dismiss(); }}>{t('plugin-notice-open')}</button>
        <button type="button" className="kit-btn kit-btn--ghost kit-btn--sm" onClick={pluginPresentation.dismiss}>{t('plugin-notice-dismiss')}</button>
      </div>
    </div>}
  </>;
}
