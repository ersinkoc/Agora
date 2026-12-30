// t-10944 (ADR-0088 Amendment B): an agent's pane says, in one line, that a server of its came up — its machine noticed it, or the
// agent said so (`preview_suggest`) — with Preview, which brings the Preview pane and its card into view. It never opens a forward.
// The line is news: it says the suggestions the Preview pane has not shown in this window yet (t-10930's `seenMs`, per machine and by the
// suggestions' own times, never this window's clock), and goes once the pane showed them, the port is open as a preview, or the person
// dismissed it.
import type { MenuItem } from '../layout/Menu';
import { useRef } from 'react';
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
    .filter((s) => s.agentId === agentId && !s.fromOpen && s.atMs > (state.seenMs?.get(s.node) ?? 0) && !forwards.some((f) => f.node === s.node && f.port === s.port))
    .sort((a, b) => b.atMs - a.atMs);
}

const FOCUSABLE = 'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';

/** t-10983: the control after `box` in the page's order, where a keyboard's focus goes when `box` leaves under it. */
function nextFocusable(box: HTMLElement): HTMLElement | undefined {
  return [...document.querySelectorAll<HTMLElement>(FOCUSABLE)].find((e) => !box.contains(e) && !e.closest('[hidden], [inert], [aria-hidden="true"]')
    && (box.compareDocumentPosition(e) & Node.DOCUMENT_POSITION_FOLLOWING) !== 0);
}

/** t-10983: after Preview, a keyboard's focus that the line (or the page it was on) took with it goes to the Preview pane once it is
 *  drawn: its pane in the window, else its first control (the phone). Focus put anywhere else is left alone. */
export function focusPreviewWhenShown(frames = 30): void {
  if (typeof requestAnimationFrame === 'undefined') return;
  const look = (left: number) => {
    const lost = !document.activeElement || document.activeElement === document.body;
    const pane = document.querySelector<HTMLElement>('.preview-pane');
    if (lost && pane) {
      (pane.closest<HTMLElement>('[id^="pane-"]') ?? pane.querySelector<HTMLElement>(FOCUSABLE))?.focus();
      return;
    }
    // The line goes a few frames after the pane showed its suggestion; until then the focus is still on its Preview.
    if (left > 0) requestAnimationFrame(() => look(left - 1));
  };
  requestAnimationFrame(() => look(frames));
}

export function previewItems(id: string, state: PreviewState | undefined, actions: PreviewActions | undefined,
  show: (() => void) | undefined, machine: (node: string) => string, said = previewNoticeOf(state, id)): MenuItem[] {
  const first = said[0];
  if (!show || !first) return [];
  const port = String(first.port);
  const items: MenuItem[] = [{ label: t('preview-notice-open'), hint: port, icon: 'monitor', run: () => { show(); focusPreviewWhenShown(); } }];
  const dismiss = actions?.dismiss;
  if (dismiss) items.push({ label: said.length > 1 ? t('preview-notice-dismiss-all', { count: said.length })
    : t('preview-suggestion-dismiss-port', { port, machine: visible(machine(first.node)) }), run: () => said.forEach(dismiss) });
  return items;
}

export function previewWords(first: PreviewSuggestion, count: number) {
  const port = String(first.port);
  // The agent's own words stay on the Preview pane's card: the line is short, and the note is the agent's (untrusted) text. In a narrow
  // header the icon stays in view, with the full announcement in its accessible name.
  const words = t(first.note ? 'preview-notice-said' : 'preview-notice-started', { port });
  const more = count > 1 ? t('preview-notice-more', { count: count - 1 }) : '';
  const announcement = more ? `${words} ${more}` : words;
  return { words, more, announcement };
}

export function PreviewNotice({ agentId, state, actions, machineName, onPreview, className = '', compact }: {
  compact?: boolean;
  agentId: string;
  state: PreviewState | undefined;
  actions: PreviewActions | undefined;
  machineName: (node: string) => string;
  onPreview: (() => void) | undefined;
  className?: string;
}) {
  const box = useRef<HTMLDivElement>(null);
  const said = previewNoticeOf(state, agentId);
  const first = said[0];
  if (!first || !onPreview) return null;
  const port = String(first.port);
  const { words, more, announcement } = previewWords(first, said.length);
  if (compact) return <button type="button" className="agent-head-preview ide-chip" data-preview-notice={port}
    title={announcement} aria-label={t('preview-notice-open') + ' · ' + announcement}
    onClick={() => { onPreview(); focusPreviewWhenShown(); }}>
    <Icon name="monitor" className="size-4" />
    <span className="agent-head-preview__port">{port}</span>
    <span className="ide-iconbtn__dot" aria-hidden />
  </button>;
  const dismiss = actions?.dismiss;
  return (
    <div ref={box} role="note" data-preview-notice={first.port} className={`flex min-w-0 items-center gap-2 border-b border-line bg-surface-1 px-3 py-1 text-caption text-muted ${className}`}>
      <Icon name="monitor" className="size-3.5 flex-none text-accent" />
      <span className="min-w-0 flex-1 wrap-anywhere">
        <span className="text-ink">{words}</span>{more && <> {more}</>}
      </span>
      <Button size="sm" variant="ghost" className="flex-none" onClick={() => { onPreview(); focusPreviewWhenShown(); }}>{t('preview-notice-open')}</Button>
      {dismiss && <button type="button" className="ide-iconbtn flex-none" onClick={() => {
          // The line goes with its last suggestion: a keyboard's focus moves on to what follows it rather than out of the page.
          const line = box.current;
          if (line?.contains(document.activeElement)) nextFocusable(line)?.focus();
          for (const s of said) dismiss(s);
        }}
        aria-label={said.length > 1 ? t('preview-notice-dismiss-all', { count: said.length })
          : t('preview-suggestion-dismiss-port', { port, machine: visible(machineName(first.node)) })}>
        <Icon name="close" className="size-3.5" />
      </button>}
    </div>
  );
}
