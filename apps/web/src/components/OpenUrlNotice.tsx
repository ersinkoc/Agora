// ADR-0196 (B, C): a program the agent runs asked its machine to open an address; the machine offers it here instead of opening it
// where nobody sees it. One line in the agent's pane, in the place and style of the "Started a server" line (t-10944): "<agent> wants to
// open <host/path> · Open · Dismiss", or Preview for an address on the machine's own loopback (A1). Open asks the machine for the full
// address and opens it on this computer; the line never shows the address's query, which can hold a sign-in's code.
import { useState } from 'react';
import { t } from '../i18n';
import { errorText } from '../net/errorText';
import { offerText, type OpenUrlOffer } from '../net/openUrl';
import type { PreviewActions, PreviewState } from '../layout/panels';
import { Button } from './kit';
import { previewNoticeOf } from './PreviewNotice';
import { Icon } from './Icon';

/** The agent's live offers the line says, newest first. Empty without previews here. */
export function openUrlNoticeOf(state: PreviewState | undefined, agentId: string): OpenUrlOffer[] {
  if (!state || !agentId) return [];
  return (state.offers ?? []).filter((o) => o.agentId === agentId).sort((a, b) => b.atMs - a.atMs);
}

export function OpenUrlNotice({ agentId, agentName, state, actions, onPreview, className = '' }: {
  agentId: string;
  agentName: string;
  state: PreviewState | undefined;
  actions: PreviewActions | undefined;
  onPreview: (() => void) | undefined;
  className?: string;
}) {
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState<{ offer: string; text: string } | undefined>(undefined);
  const said = openUrlNoticeOf(state, agentId);
  const first = said[0];
  if (!first || !actions?.take) return null;
  const take = actions.take;
  const where = offerText(first);
  const more = said.length > 1 ? t('open-url-notice-more', { count: said.length - 1 }) : '';
  const preview = first.loopback && onPreview;
  // One Preview per port (agent-272's read): while the agent's "Started a server" line above says this port, that line's Preview is
  // the way in, and this one has no button of its own. Open is never offered for a loopback address: it would open the person's own
  // computer, not the agent's machine.
  const serverLine = first.loopback && previewNoticeOf(state, agentId).some((s) => s.node === first.node && s.port === first.port);
  const failure = failed?.offer === first.offerId ? failed.text : '';
  return (
    <div role="note" data-open-url-offer={first.offerId} className={`flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1 border-b border-line bg-surface-1 px-3 py-1 text-caption text-muted ${className}`}>
      <Icon name="globe" className="size-3.5 flex-none text-accent" />
      <span className="min-w-0 flex-1 wrap-anywhere">
        {/* The host and path as the machine read them: plain text, never a link this line follows by itself. */}
        <span className="text-ink">{t('open-url-notice', { agent: agentName, address: where })}</span>{more && <> {more}</>}
        {/* A sign-in waiting for its callback on the agent's machine: its own line, under the sentence. */}
        {first.callbackPort > 0 && <span className="block">{t('open-url-notice-sign-in')}</span>}
        {failure && <span role="alert" className="block text-danger">{failure}</span>}
      </span>
      {serverLine || (first.loopback && !preview) ? null : preview ? (
        <Button size="sm" variant="ghost" className="flex-none" onClick={() => onPreview()}>{t('preview-notice-open')}</Button>
      ) : (
        <Button size="sm" variant="ghost" className="flex-none" disabled={busy} onClick={async () => {
          setBusy(true);
          setFailed(undefined);
          const r = await take(first);
          setBusy(false);
          if (!r.ok) setFailed({ offer: first.offerId, text: errorText(r.code, { reason: r.reason }) ?? t('open-url-notice-failed') });
        }}>{t('open-url-notice-open')}</Button>
      )}
      {actions.dismissOffer && <button type="button" className="ide-iconbtn flex-none" onClick={() => { for (const o of said) actions.dismissOffer?.(o); }}
        aria-label={said.length > 1 ? t('open-url-notice-dismiss-all', { count: said.length }) : t('open-url-notice-dismiss', { address: where })}>
        <Icon name="close" className="size-3.5" />
      </button>}
    </div>
  );
}
