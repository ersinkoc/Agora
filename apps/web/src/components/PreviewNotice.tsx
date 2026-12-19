// t-10944 (ADR-0088 Amendment B): an agent's pane says, in one line, that a server of its came up — its machine noticed it, or the
// agent said so (`preview_suggest`) — with Preview, which brings the Preview pane and its card into view. It never opens a forward.
// The line is news: it says the suggestions the Preview pane has not shown in this window yet (t-10930's `seenMs`, per machine and by the
// suggestions' own times, never this window's clock), and goes once the pane showed them, the port is open as a preview, or the person
// dismissed it.
import { t } from '../i18n';
import { visible } from '../net/hidden';
import type { PreviewSuggestion } from '../net/preview';
import type { PreviewActions, PreviewState } from '../layout/panels';
import { Button } from './kit';
import { Icon } from './Icon';

/** The agent's suggestions the line says, newest first: unseen, not dismissed, not open as a preview. Empty without previews here. */
export function previewNoticeOf(state: PreviewState | undefined, agentId: string): PreviewSuggestion[] {
  if (!state || !agentId) return [];
  // Read with care: the line is drawn in every agent's view, so a state without its lists (a stand-in, an older shape) says nothing.
  const forwards = state.forwards ?? [];
  return (state.suggestions ?? [])
    .filter((s) => s.agentId === agentId && s.atMs > (state.seenMs?.get(s.node) ?? 0) && !forwards.some((f) => f.node === s.node && f.port === s.port))
    .sort((a, b) => b.atMs - a.atMs);
}

export function PreviewNotice({ agentId, state, actions, machineName, onPreview, className = '' }: {
  agentId: string;
  state: PreviewState | undefined;
  actions: PreviewActions | undefined;
  machineName: (node: string) => string;
  onPreview: (() => void) | undefined;
  className?: string;
}) {
  const said = previewNoticeOf(state, agentId);
  const first = said[0];
  if (!first || !onPreview) return null;
  const port = String(first.port);
  // The agent's own words stay on the Preview pane's card: the line is short, and the note is the agent's (untrusted) text. In a narrow
  // pane it wraps rather than cut, so the port is never what falls off.
  const words = t(first.note ? 'preview-notice-said' : 'preview-notice-started', { port });
  const more = said.length > 1 ? t('preview-notice-more', { count: said.length - 1 }) : '';
  const dismiss = actions?.dismiss;
  return (
    <div role="note" data-preview-notice={first.port} className={`flex min-w-0 items-center gap-2 border-b border-line bg-surface-1 px-3 py-1 text-caption text-muted ${className}`}>
      <Icon name="monitor" className="size-3.5 flex-none text-accent" />
      <span className="min-w-0 flex-1 wrap-anywhere">
        <span className="text-ink">{words}</span>{more && <> {more}</>}
      </span>
      <Button size="sm" variant="ghost" className="flex-none" onClick={onPreview}>{t('preview-notice-open')}</Button>
      {dismiss && <button type="button" className="ide-iconbtn flex-none" onClick={() => { for (const s of said) dismiss(s); }}
        aria-label={said.length > 1 ? t('preview-notice-dismiss-all', { count: said.length })
          : t('preview-suggestion-dismiss-port', { port, machine: visible(machineName(first.node)) })}>
        <Icon name="close" className="size-3.5" />
      </button>}
    </div>
  );
}
