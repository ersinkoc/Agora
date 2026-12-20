// ADR-0196 (D2): a real browser runs in the agent's process tree on its machine, where the person is not. One line in the agent's pane,
// next to the open-address line: "A browser is open on <machine>" (a count when there are several; "with no window" for browsers that
// draw none), with Close. Close asks the machine to end the newest browser, never the agent. The machine says it; the window shows the
// machine's words as plain text.
import { useState } from 'react';
import { t } from '../i18n';
import { errorText } from '../net/errorText';
import { devtoolsViewable, type OpenBrowser } from '../net/browsers';
import type { PreviewActions, PreviewState } from '../layout/panels';
import { Button } from './kit';
import { Icon } from './Icon';

/** The agent's browsers the line says, newest first. Empty without previews here (the owner's window). */
export function browserNoticeOf(state: PreviewState | undefined, agentId: string): OpenBrowser[] {
  if (!state || !agentId) return [];
  return (state.browsers ?? []).filter((b) => b.agentId === agentId).sort((a, b) => b.atMs - a.atMs || (a.browserId < b.browserId ? 1 : -1));
}

export function BrowserNotice({ agentId, state, actions, machineName, machineOnline, onPreview, className = '' }: {
  agentId: string;
  state: PreviewState | undefined;
  actions: PreviewActions | undefined;
  machineName: (node: string) => string;
  /** Close is offered only while the browser's machine is there: otherwise it can only fail. Absent: assumed there. */
  machineOnline?: (node: string) => boolean;
  /** Opens the Preview pane, where the browser's own card is (D3). Absent: no View. */
  onPreview?: () => void;
  className?: string;
}) {
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState<{ browser: string; text: string } | undefined>(undefined);
  const said = browserNoticeOf(state, agentId);
  const first = said[0];
  if (!first || !actions?.closeBrowser) return null;
  const close = actions.closeBrowser;
  const params = { machine: machineName(first.node), count: said.length };
  // One sentence with a count; "open" when any of them draws a window, else the ones with no window.
  const sentence = t(said.some((b) => b.headed) ? 'browser-notice-open' : 'browser-notice-headless', params);
  // ADR-0196 (D3): View only for a browser that says it accepts this window's origin (or `*`); none of its words otherwise.
  const viewable = !!onPreview && machineOnline?.(first.node) !== false && said.some((b) => devtoolsViewable(b));
  const failure = failed?.browser === first.browserId ? failed.text : '';
  // Close ends the newest only, so with several the button says so in its name (the word on it stays "Close").
  const name = said.length > 1 ? t('browser-notice-close-newest') : undefined;
  return (
    <div role="note" data-browser-notice={first.browserId} className={`flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1 border-b border-line bg-surface-1 px-3 py-1 text-caption text-muted ${className}`}>
      <Icon name="globe" className="size-3.5 flex-none" />
      <span className="min-w-0 flex-1 wrap-anywhere">
        <span className="text-ink">{sentence}</span>
        {failure && <span role="alert" className="block text-danger">{failure}</span>}
      </span>
      {viewable && <Button size="sm" variant="ghost" className="flex-none" title={t('browser-notice-view-hint')} onClick={() => onPreview?.()}>{t('browser-notice-view')}</Button>}
      <Button size="sm" variant="ghost" className="flex-none" disabled={busy || machineOnline?.(first.node) === false} aria-label={name} title={name} onClick={async () => {
        setBusy(true);
        setFailed(undefined);
        const r = await close(first);
        setBusy(false);
        if (!r.ok) setFailed({ browser: first.browserId, text: errorText(r.code, { reason: r.reason }) ?? t('browser-notice-close-failed') });
      }}>{t('browser-notice-close')}</Button>
    </div>
  );
}
