import { writeClipboardText } from '../net/clipboard';
import { TaskRefText } from './TaskRef';
import { memo, useEffect, useMemo, useRef, useState, type ReactNode, type RefObject } from 'react';
import { getLanguage, t } from '../i18n';
import { useLanguage } from '../useLanguage';
import type { CallStatus, ChatImageLine, ChatImageType, ChatLine } from '../net/chat';
import { sentImage } from '../net/sentImages';
import { bytesLabel } from '../net/view';
import { parseHunks } from '../net/diff';
import { blocks, inlines, type Block, type Inline } from '../net/markdown';
import { titleSays, toolView, type ToolAction } from '../net/tool';
import { actionOf, changedFiles, stepsSummary, type GroupFlag, type TranscriptItem } from '../net/transcript';
import { callMs, currentStep, foldReads, outputTail, pathParts, planProgress, planSteps, stepColour, type StepColour, type StepRow, type StepStatus } from '../net/chatView';
import { duration, preciseDuration } from '../net/time';
import { useHighlightedCode } from '../highlight/useHighlight';
import { Icon, type IconName } from './Icon';
import { AgentAvatar } from './kit';
import { applyCommand } from '../net/slash';
import type { CommandModel } from '../model';
import { StateMark } from './StateBadge';
import { alwaysText } from '../net/always';
import { visible } from '../net/hidden';
import { visibleText } from '../net/untrustedText';

// How one conversation entry looks. Everything here was written by an agent or a person: it is drawn as React text, never as HTML
// (the one exception is the syntax highlighter's own output, which is escaped text inside <span class> tags).

const ICONS: Record<ToolAction, IconName> = {
  read: 'files', edit: 'pencil', run: 'terminal', search: 'search', fetch: 'globe', delete: 'trash', move: 'move', think: 'think', other: 'step',
};

function Inlines({ parts }: { parts: Inline[] }) {
  return <>{parts.map((p, i) => p.kind === 'code'
    ? <code key={i} className="rounded-xs bg-surface-2 px-1 py-px font-mono text-[0.92em]">{visible(p.text)}</code>
    : p.kind === 'strong' ? <strong key={i} className="font-semibold text-ink"><TaskRefText text={p.text} /></strong>
      // `href` passed `safeLink` when it was read: http or https only. It opens without access to this window. On a touch screen it reaches
      // into the lines above and below (#1073); its text, in the inner span, stays above a neighbouring link's reach (`.tap-inline`).
      // Its tooltip, and the conversation's hint (LinkHint.tsx), say where it goes (F2540).
      : p.kind === 'link' && p.href ? <a key={i} href={p.href} target="_blank" rel="noopener noreferrer" title={p.href} data-chat-link className="tap-inline text-accent underline underline-offset-2 hover:brightness-110"><span>{visibleText(p.text)}</span></a>
        : <span key={i}><TaskRefText text={p.text} /></span>)}</>;
}

// What a person copies: the text as written. Always reachable by keyboard (it shows on focus even where it hides until hover).
export function CopyButton({ text, label, className = '' }: { text: string; label?: string; className?: string }) {
  const [feedback, setFeedback] = useState<'copied' | 'failed'>();
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const copyGen = useRef(0);
  useEffect(() => {
    copyGen.current++;
    if (timer.current !== undefined) { clearTimeout(timer.current); timer.current = undefined; }
    setFeedback(undefined);
  }, [text]);
  useEffect(() => () => { copyGen.current++; if (timer.current !== undefined) clearTimeout(timer.current); }, []);
  if (typeof navigator === 'undefined') return null;
  const name = t(feedback === 'copied' ? 'chat-copied' : label ?? 'chat-copy');
  const show = (gen: number, result: typeof feedback) => {
    if (copyGen.current !== gen) return;
    setFeedback(result);
    clearTimeout(timer.current);
    timer.current = setTimeout(() => { timer.current = undefined; setFeedback(undefined); }, 1500);
  };
  return (
    <button type="button" className={`ide-iconbtn size-6 ${className}`} aria-label={name} title={feedback === 'failed' ? t('fm-copy-failed') : name}
      onClick={() => {
        const gen = ++copyGen.current;
        void writeClipboardText(text).then(() => show(gen, 'copied'), () => show(gen, 'failed'));
      }}>
      <Icon name={feedback === 'copied' ? 'check' : 'copy'} className="size-3.5" />
      <span className="sr-only" role="status">{feedback === 'failed' ? t('fm-copy-failed') : ''}</span>
    </button>
  );
}
const HOVER = 'opacity-0 transition-opacity duration-150 group-hover/msg:opacity-100 focus-visible:opacity-100 max-md:opacity-100 pointer-coarse:opacity-100';

function CodeBlock({ lang, text }: { lang: string; text: string }) {
  const shown = visible(text);
  const html = useHighlightedCode(lang, shown);
  return (
    <div className="overflow-hidden rounded-s border border-codeblock-line bg-codeblock text-codeblock-ink">
      <div className="flex h-7 items-center justify-between gap-2 border-b border-codeblock-line ps-3 pe-1 text-xs text-muted pointer-coarse:h-11"><span className="font-mono">{lang || t('chat-code')}</span><CopyButton text={text} /></div>
      <pre dir="ltr" className="m-0 max-h-96 overflow-auto p-3 font-mono text-xs leading-5">
        {html ? <code dangerouslySetInnerHTML={{ __html: html }} /> : <code>{shown}</code>}
      </pre>
    </div>
  );
}

function BlockView({ block }: { block: Block }) {
  switch (block.kind) {
    case 'heading': return <p className="m-0 mt-1 text-[0.9375rem] font-semibold text-ink"><Inlines parts={block.inlines} /></p>;
    case 'list': {
      const items = block.items.map((it, i) => <li key={i} className="whitespace-pre-wrap"><Inlines parts={it} /></li>);
      return block.ordered ? <ol start={block.start} className="m-0 grid list-decimal gap-0.5 ps-5 marker:text-muted">{items}</ol> : <ul className="m-0 grid list-disc gap-0.5 ps-5 marker:text-muted">{items}</ul>;
    }
    case 'quote': return <blockquote className="m-0 border-s-2 border-line ps-3 whitespace-pre-wrap text-muted"><Inlines parts={block.inlines} /></blockquote>;
    case 'code': return <CodeBlock lang={block.lang} text={block.text} />;
    case 'table': return block.head && block.rows ? (
      // A link in its last row reaches past it to a finger on a touch screen (#1073): that must not make the table scroll up and down.
      <div className="overflow-x-auto rounded-s border border-line pointer-coarse:overflow-y-hidden">
        <table className="w-full border-collapse text-start text-[0.8125rem]">
          <thead className="bg-surface-1"><tr>{block.head.map((c, i) => <th key={i} className="border-b border-line px-3 py-1.5 text-start font-semibold text-ink"><Inlines parts={c} /></th>)}</tr></thead>
          <tbody>{block.rows.map((r, i) => <tr key={i} className="border-t border-line first:border-t-0">{r.map((c, j) => <td key={j} className="px-3 py-1.5 align-top"><Inlines parts={c} /></td>)}</tr>)}</tbody>
        </table>
      </div>
    ) : <pre dir="ltr" className="m-0 overflow-x-auto font-mono text-xs leading-5">{visible(block.text)}</pre>;
    default: return <p className="m-0 break-words whitespace-pre-wrap"><Inlines parts={block.inlines} /></p>;
  }
}

function fullStamp(atMs: number): string | undefined {
  return atMs > 0 ? new Date(atMs).toLocaleString(getLanguage(), { dateStyle: 'medium', timeStyle: 'short' }) : undefined;
}
const clock = (atMs: number): string => new Date(atMs).toLocaleTimeString(getLanguage(), { hour: '2-digit', minute: '2-digit' });

// What the agent said, with the Markdown it writes drawn as such. It grows in place while it streams: the parsed blocks of text that did
// not change keep their elements, so nothing above the end moves or flickers.
const Reply = memo(function Reply({ text, atMs }: { text: string; atMs: number }) {
  useLanguage();
  const parsed = useMemo(() => blocks(text), [text]);
  return (
    <div className="chat-agent group/msg relative isolate max-w-3xl" title={fullStamp(atMs)} data-role="agent">
      <span className="sr-only">{t('chat-agent')}: </span>
      <div className="grid gap-2 leading-relaxed">{parsed.map((b, i) => <BlockView key={i} block={b} />)}</div>
      {/* On a touch screen it is always shown at full size, so it sits under the reply rather than over its top corner, where it would
          cover a code block's own Copy or the end of the first line (#1073): in the reply's own meta row, end-aligned beside its time, as
          a message's foot (t-11614 F13). That row is as tall as the button alone was; with a mouse the reply has no row, Copy shows on hover. */}
      <CopyButton text={text} label="chat-copy-reply" className={`absolute end-0 top-0 pointer-coarse:hidden ${HOVER}`} />
      <div className="hidden items-center justify-end gap-2 text-xs text-muted pointer-coarse:flex" data-reply-foot>
        {atMs > 0 && <span>{clock(atMs)}</span>}
        <CopyButton text={text} label="chat-copy-reply" />
      </div>
    </div>
  );
});

/** The call the agent runs now: the newest one in this turn whose node says it is in progress (ADR-0090). An older node says nothing
 *  per call. A call before the person's last prompt that was sent belongs to an earlier turn, which ended (#908), whatever it says. */
export function runningCall(lines: readonly ChatLine[]): ChatLine | undefined {
  for (let i = lines.length - 1; i >= 0; i--) {
    const l = lines[i];
    if (!l) continue;
    if (l.role === 'user' && !l.queued) return undefined;
    if (l.kind === 'tool' && l.status === 'in_progress') return l;
  }
  return undefined;
}

// The line at the end of the log while the agent works (t-11614 F11): the call it runs now in the window's words for what an agent is
// doing (ADR-0161), and how long since this window saw that call start ("Running a command · 12 s"); with no such call, "Working…".
// The seconds are counted from this window's own clock (the node's start time is on another clock) and kept out of what a screen reader
// is told, so the status speaks once per step. Its own component, so the tick redraws this line alone.
export function WorkingLine({ lines }: { lines: readonly ChatLine[] }) {
  const call = runningCall(lines);
  const id = call?.id;
  const seen = useRef<{ id?: number; at: number }>({ at: 0 });
  if (seen.current.id !== id) seen.current = { id, at: Date.now() };
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (id === undefined) return;
    setNow(Date.now());
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, [id]);
  const words = call ? t(`activity-${actionOf(call, toolView(call.text).action)}-none`) : t('chat-working');
  const ran = call ? now - seen.current.at : 0;
  return (
    <div className="flex min-w-0 items-center gap-2 text-xs text-muted" data-working-line>
      <StateMark state="working" />
      {/* Words and seconds in one run of text, so the dot has one space each side, as in every " · " line. */}
      <span className="min-w-0 truncate">
        <span role="status">{words}</span>
        {ran >= 1000 && <span aria-hidden className="tabular-nums" data-working-time>{` · ${duration(ran)}`}</span>}
      </span>
    </div>
  );
}

// What a person said: a tinted bubble on the right, and under it, outside the bubble, one quiet row with its time and Copy (t-11614 F8),
// so a one-line prompt is a one-line bubble. The hover group spans both, so Copy shows while the pointer is on either.
// ADR-0090: a prompt that waits behind the turn that runs says "Waiting", and one the node said it will not send says "Not sent"
// (`state`), beside its time; either way the bubble is drawn quieter, as what it is.
export const UserText = memo(function UserText({ line, state }: { line: ChatLine; state?: 'waiting' | 'not-sent' }) {
  useLanguage();
  // ADR-0199 Amendment B: a message of images with no words draws its images alone: no empty line under them, nothing to copy.
  const words = line.text !== '' || !line.images?.length;
  return (
    <div className="group/msg ms-auto flex max-w-[88%] flex-col items-end gap-1 max-md:max-w-full" data-user-message>
      <div className={`max-w-full rounded-l rounded-ee-xs border bg-personentry text-personentry-ink px-3.5 py-2.5 ${state ? 'border-dashed border-[var(--person-entries-line,var(--line-accent))] opacity-80' : 'border-personentry-line'}`} title={fullStamp(line.atMs)} data-role="user" data-queued={state}>
        {!words && <span className="sr-only">{t('chat-you')}: </span>}
        {line.images && <SentImages images={line.images} />}
        {words && <div className="break-words whitespace-pre-wrap"><span className="sr-only">{t('chat-you')}: </span>{visibleText(line.text)}</div>}
      </div>
      {/* Copy leads, so the time ends where the bubble ends while Copy is hidden (with a mouse, until hover). */}
      <div className="flex items-center justify-end gap-2 text-xs text-muted" data-user-foot>
        {words && <CopyButton text={line.text} label="chat-copy-message" className={HOVER} />}
        {state && <span className="ide-chip h-5 px-1.5">{t(state === 'waiting' ? 'chat-queued-mark' : 'chat-not-sent-mark')}</span>}
        {line.atMs > 0 && <span>{clock(line.atMs)}</span>}
      </div>
    </div>
  );
});

// ADR-0199 Amendment A (docs/ux/image-paste.md section 5a): the images a person's message carried, above its words. This window's own
// upload shows its thumbnail (net/sentImages.ts); any other (another window, a reload, an older message) is a tile with its size, and its
// type in its name. Nothing here reads an image from anywhere: an id names nothing that can be fetched.
const IMAGE_TYPE: Record<ChatImageType, string> = { 'image/png': 'PNG', 'image/jpeg': 'JPEG', 'image/gif': 'GIF', 'image/webp': 'WebP' };
function SentImages({ images }: { images: readonly ChatImageLine[] }) {
  return (
    <ul className="chat-images" aria-label={t('chat-images', { count: images.length })} data-chat-images>
      {images.map((image, i) => {
        const held = sentImage(image.id);
        const size = bytesLabel(image.size);
        const words = size ? t('chat-image', { kind: IMAGE_TYPE[image.mime], size }) : t('chat-image-type', { kind: IMAGE_TYPE[image.mime] });
        return (
          <li key={`${i}-${image.id}`} className="chat-images__item" title={held?.name ? visible(held.name) : words} data-chat-image={held?.thumb ? 'thumb' : 'tile'}>
            {held?.thumb
              ? <img src={held.thumb} alt={words} className="chat-images__thumb" draggable={false} />
              : <span className="chat-images__tile" role="img" aria-label={words}><Icon name="image" className="size-4 flex-none" />{size && <span aria-hidden className="tabular-nums">{size}</span>}</span>}
          </li>
        );
      })}
    </ul>
  );
}

// An agent's turn: its avatar (the kit's agent avatar, in the agent's own colour, as on its tile and rows), its name, the model it runs and when
// it began, and everything it said and did beside them.
export function Turn({ name, accent, kind, model, atMs, children }: { name: string; accent?: string; kind?: string; model?: string; atMs: number; children: ReactNode }) {
  const shown = visible(name);
  return (
    <section className="grid grid-cols-[1.75rem_minmax(0,1fr)] gap-x-3 max-md:grid-cols-[minmax(0,1fr)]" data-turn aria-label={shown}>
      <span className="max-md:hidden" data-turn-avatar><AgentAvatar accent={accent ?? 'var(--agent-slate)'} kind={kind || name} /></span>
      <div className="mb-2 flex min-w-0 items-center gap-2 text-xs text-muted">
        <b className="truncate text-[0.8125rem] font-semibold text-ink">{shown}</b>
        {model && <span className="truncate">{visible(model)}</span>}
        {atMs > 0 && <span className="flex-none">{clock(atMs)}</span>}
      </div>
      <div className="col-start-2 flex min-w-0 flex-col gap-2.5 max-md:col-start-1">{children}</div>
    </section>
  );
}

// What the agent thought, folded: "Thought for 9 s" and, opened, the text; "Thinking…" while it still thinks (ADR-0090). Collapsed by
// default and only opened by the reader. The text is untrusted (a model wrote it): plain text, never HTML, and it goes nowhere else.
export function Thought({ text, seconds, live = false }: { text: string; seconds?: number; live?: boolean }) {
  return (
    <details className="group max-w-3xl rounded-m border border-dashed border-line" data-thought={live ? 'live' : ''}>
      <summary className="flex min-h-9 pointer-coarse:min-h-11 cursor-pointer list-none items-center gap-2.5 px-3 py-1.5 text-[0.8125rem] text-muted italic hover:bg-surface-2 [&::-webkit-details-marker]:hidden">
        <Icon name="think" className="size-3.5" />
        <span>{live ? t('chat-thinking') : seconds && seconds > 0 ? t('chat-thought-for', { time: preciseDuration(seconds * 1000) }) : t('chat-act-think')}</span>
        <Icon name="chevron" className="ms-auto size-3 transition-transform motion-reduce:transition-none rtl:rotate-180 group-open:rotate-90!" />
      </summary>
      <div className="px-3.5 pt-0.5 pb-3 ps-9 text-[0.8125rem] break-words whitespace-pre-wrap text-muted italic">{visibleText(text)}</div>
    </details>
  );
}

// A title in backticks is a command or a name: it is shown as code. Inline backticks become inline code.
function inlineTitle(title: string): Inline[] {
  return /^`[^`]+`$/.test(title) ? [{ kind: 'code', text: title.slice(1, -1) }] : inlines(title);
}

const CHEVRON = 'size-3 flex-none text-muted transition-transform motion-reduce:transition-none rtl:rotate-180 group-open:rotate-90!';

// The lines of a change: a hunk bar, then each line with its number; added and deleted lines say so by glyph and bar as well as colour.
const DIFF_CAP = 200;
function DiffLines({ lines: all, fallback }: { lines: ReturnType<typeof parseHunks>['lines']; fallback: string }) {
  const [full, setFull] = useState(false);
  const lines = full ? all : all.slice(0, DIFF_CAP);
  if (all.length === 0) return <pre dir="ltr" className="m-0 max-h-60 overflow-auto bg-surface-0 p-2 font-mono text-xs">{visible(fallback)}</pre>;
  return (
    <pre dir="ltr" className="m-0 max-h-80 overflow-auto bg-surface-0 font-mono text-xs leading-5">
      {lines.map((l, i) => l.kind === 'hunk'
        ? <div key={i} className="bg-surface-2 px-3.5 py-1 text-muted">{visible(l.text)}</div>
        : (
          <div key={i} className={`grid grid-cols-[3rem_minmax(0,1fr)] ${l.kind === 'add' ? 'bg-finished/10 diff-bar-add' : l.kind === 'del' ? 'bg-removed/10 diff-bar-del' : ''}`}>
            <span aria-hidden className="pe-2.5 text-end text-muted select-none">{l.kind === 'del' ? l.oldNo : l.newNo}</span>
            <span className="whitespace-pre"><span aria-hidden className={l.kind === 'add' ? 'text-finished' : l.kind === 'del' ? 'text-removed' : ''}>{l.kind === 'add' ? '+ ' : l.kind === 'del' ? '− ' : '  '}</span>{l.text ? visible(l.text) : ' '}</span>
          </div>
        ))}
      {lines.length < all.length && <button type="button" className="block w-full border-t border-(--chat-edge) bg-surface-2 px-3.5 py-1.5 text-start text-muted hover:text-ink pointer-coarse:min-h-11" onClick={() => setFull(true)}>{t('chat-diff-show-all', { count: all.length })}</button>}
    </pre>
  );
}

const Counts = ({ added, removed }: { added: number; removed: number }) => (
  (added > 0 || removed > 0) ? <span className="flex-none font-mono text-xs"><span className="text-finished">+{added}</span> <span className="text-removed">−{removed}</span></span> : null
);

// Where a call is in its life, as a mark: a spinner while it runs (a still ring when motion is reduced), a hollow ring while it waits, a tick
// when it is done and a cross when it failed. Said in words for a screen reader. Only drawn when the node sends a status (ADR-0090).
// #908: a call whose turn is over but that never said it finished (Stop turn, or the agent moved on) is `stopped`: a still square.
type ShownStatus = CallStatus | 'stopped';
const MARKS: Record<ShownStatus, string> = { pending: 'tool-status-pending', in_progress: 'tool-status-running', completed: 'tool-status-done', failed: 'tool-status-failed', stopped: 'tool-status-stopped' };
/** What a call's mark says: its own status, or `stopped` when its turn is over and it still says it runs or waits. */
export const shownStatus = (status: CallStatus, turnOver: boolean): ShownStatus => (turnOver && (status === 'in_progress' || status === 'pending') ? 'stopped' : status);
export function CallMark({ status }: { status: ShownStatus }) {
  const label = t(MARKS[status]);
  const box = 'grid size-4 flex-none place-items-center';
  switch (status) {
    case 'in_progress': return <span role="img" aria-label={label} title={label} className={box}><span className="size-3.5 animate-spin rounded-full border-2 border-line border-t-working motion-reduce:animate-none" /></span>;
    case 'pending': return <span role="img" aria-label={label} title={label} className={box}><span className="size-3 rounded-full border-2 border-dashed border-muted" /></span>;
    case 'completed': return <span role="img" aria-label={label} title={label} className={`${box} text-finished`}><Icon name="check" className="size-3.5" /></span>;
    case 'failed': return <span role="img" aria-label={label} title={label} className={`${box} text-removed`}><Icon name="close" className="size-3.5" /></span>;
    case 'stopped': return <span role="img" aria-label={label} title={label} className={`${box} text-muted`}><svg aria-hidden viewBox="0 0 16 16" className="size-3 fill-current"><rect x="3" y="3" width="10" height="10" rx="1.5" /></svg></span>;
  }
}

// What a call printed: the last lines (the end of a run is what matters), the rest on request. Text from a tool: plain text.
const OUTPUT_TAIL = 12;
function OutputBlock({ text, cut, failed = false }: { text: string; cut?: boolean; failed?: boolean }) {
  const [full, setFull] = useState(false);
  const tail = useMemo(() => outputTail(text, full ? Number.MAX_SAFE_INTEGER : OUTPUT_TAIL), [text, full]);
  return (
    <div data-output={failed ? 'failed' : ''}>
      <pre dir="ltr" className={`m-0 max-h-60 overflow-auto font-mono text-xs leading-5 break-all whitespace-pre-wrap ${failed ? 'text-danger' : 'text-muted'}`}>{visible(tail.text)}</pre>
      {tail.hidden > 0 && <button type="button" className="mt-1 text-xs text-muted underline underline-offset-2 hover:text-ink pointer-coarse:min-h-11" onClick={() => setFull(true)}>{t('chat-diff-show-all', { count: tail.hidden + OUTPUT_TAIL })}</button>}
      {cut && <p className="m-0 mt-1 text-xs text-muted">{t('tool-output-cut')}</p>}
    </div>
  );
}

// The files a call touched, as chips (a path the node gave; never a link the window follows). The first two, then how many more.
const baseName = (p: string): string => p.slice(p.replace(/\\/g, '/').lastIndexOf('/') + 1) || p;
function PlaceChips({ places, skip }: { places: readonly { path: string; line: number }[]; skip?: string }) {
  const list = places.filter((p) => p.path !== skip);
  if (list.length === 0) return null;
  return <>
    {list.slice(0, 2).map((p, i) => <code key={`${p.path}:${p.line}`} dir="ltr" title={visible(p.line > 0 ? `${p.path}:${p.line}` : p.path)} data-place className={`min-w-0 max-w-40 truncate rounded-xs border border-(--chat-edge) bg-surface-2 px-2 py-0.5 font-mono text-xs text-muted ${i > 0 ? 'max-md:hidden' : ''}`}>{visible(baseName(p.path))}{p.line > 0 ? `:${p.line}` : ''}</code>)}
    {list.length > 2 && <span className="flex-none text-xs text-muted max-md:hidden">+{list.length - 2}</span>}
  </>;
}

// ADR-0138: a step's colour as the class that sets it (the icon, the strip's segment): its kind's, or the red when its call failed.
const COLOUR: Record<StepColour, string> = { read: 'step-kind-read', search: 'step-kind-search', edit: 'step-kind-edit', run: 'step-kind-run', failed: 'step-kind-failed', plain: 'step-kind-plain' };
// The kinds whose subject is a file: shown as a dim folder and a whole, bold file name (the folder gives way first on a narrow row).
const ON_FILES: ReadonlySet<ToolAction> = new Set(['read', 'edit', 'delete', 'move']);
// The kinds that have a verb of their own for a title that only names the subject ("Read store.ts", "Ran npm test").
const VERBS: ReadonlySet<ToolAction> = new Set(['read', 'edit', 'run', 'search', 'fetch', 'delete', 'move']);

function PathText({ path }: { path: string }) {
  const { dir, base } = pathParts(path);
  return (
    <span dir="ltr" title={visible(path)} className="flex min-w-[min(4.5rem,100%)] @max-[16rem]/steps:min-w-[min(3rem,100%)] font-mono text-xs" data-path>
      {dir && <span className="min-w-0 shrink-[100] truncate text-muted">{visible(dir)}</span>}
      <span className="min-w-0 truncate font-semibold text-ink">{visible(base)}</span>
    </span>
  );
}
// How many lines a written file has: its line breaks, and a last line without one.
const lineCount = (text: string): number => (text === '' ? 0 : text.replace(/\n$/, '').split('\n').length);

const SubjectText = ({ action, subject }: { action: ToolAction; subject: string }) => (ON_FILES.has(action)
  ? <PathText path={subject} />
  : <code dir="ltr" className="min-w-0 truncate font-mono text-xs text-muted">{visible(subject)}</code>);

// Whether the agent's title says no more than its verb and the subject ("Read src/a.rs", "`npm test`"): then the row says it in the
// window's own words, the verb and the subject. A title that says more is shown as the agent wrote it.
function onlyNamesSubject(title: string, subject: string): boolean {
  if (!subject) return false;
  if (!title) return true;
  if (!titleSays(title, subject)) return false;
  const base = subject.split(/[\\/]/).pop() ?? '';
  const rest = title.replace(subject, '').replace(base, '').replace(/`/g, '').trim();
  return !/\s/.test(rest);
}

const StepIcon = ({ colour, action }: { colour: StepColour; action: ToolAction }) => (
  <span aria-hidden className={`step-icon relative z-[1] ${COLOUR[colour]}`}><Icon name={ICONS[action]} className="size-3" /></span>
);
const ROW = 'flex min-h-9 pointer-coarse:min-h-11 min-w-0 items-center gap-2.5 px-3 py-1 text-[0.8125rem]';
// What sits under a row, past the timeline: an edit's change, a failed call's output, the folded input.
const UNDER = 'ms-11 me-3 mb-1.5 overflow-hidden rounded-s';

// One thing the agent did (ADR-0138): a round icon in its kind's colour on the group's timeline, the verb and the file or command (or the
// agent's own title when it says more), and the full input folded underneath. An edit that has its diff shows the change under its row.
// With the node's data (ADR-0090) the row also has the call's status mark, how long it took, the files it touched and, folded, what it
// printed; what a failed call printed is shown open under its row, on the red tint, whenever the call fails.
const ToolStep = memo(function ToolStep({ line, diff, ended = false }: { line: ChatLine; diff?: ChatLine; ended?: boolean }) {
  useLanguage();
  const v = useMemo(() => toolView(line.text), [line.text]);
  const d = useMemo(() => (diff ? parseHunks(diff.text) : undefined), [diff]);
  const action = actionOf(line, v.action);
  const took = callMs(line);
  // A command that is running shows its output from the start (read once; afterwards the fold is the reader's).
  const [runOpen] = useState(() => line.status === 'in_progress' && !ended && !!line.output);
  const status = line.status && shownStatus(line.status, ended);
  const failedOutput = line.status === 'failed' && !!line.output;
  // The verb is past tense ("Edited", "Ran"): only for a call that is done (or whose node sends no status), and for a command or search that
  // failed (it did run). A call that waits, runs, was stopped, or a change that failed keeps the agent's own title.
  const plain = !v.raw && (line.status === undefined || line.status === 'completed' || (line.status === 'failed' && (action === 'run' || action === 'search')))
    && onlyNamesSubject(v.title, v.subject);
  const showsSubject = v.subject && !titleSays(v.title, v.subject);
  const done = line.status === undefined || line.status === 'completed';
  // With no title of the agent's: the kind's word ("Planned" for a plan step that is done), or a tool's bare name when the window has
  // no word for what it did and nothing says what it was about.
  const title = v.title
    ? <Inlines parts={inlineTitle(visible(v.title))} />
    : action === 'think' && done ? t('tool-did-think') : action === 'other' && v.name && !v.subject ? visible(v.name) : t(`tool-${action}`);
  // A whole file written (its `content` argument) with no change of it to show, as a Write that made a file: the row says "Wrote" and
  // how long the file is (t-5520). An overwrite whose change the agent's record gave reads as an edit, with the change under it.
  const written = action === 'edit' && !diff ? v.details.find(([k]) => k === 'content')?.[1] : undefined;
  const verb = written !== undefined ? t('tool-did-write') : action === 'run' && v.code ? t('tool-did-run-code') : t(`tool-did-${action}`);
  const heading = v.raw
    ? <span className="min-w-0 flex-1 truncate font-mono text-xs text-muted">{visible(v.raw)}</span>
    : plain
      ? <>
        <span className="flex-none font-semibold text-ink">{VERBS.has(action) ? verb : title}</span>
        <SubjectText action={action} subject={v.subject} />
        {written !== undefined && <span className="flex-none text-xs text-muted tabular-nums" data-wrote-lines>{` · ${t('tool-wrote-lines', { count: lineCount(written) })}`}</span>}
        {line.locations && <PlaceChips places={line.locations} skip={v.subject} />}
      </>
      : <>
        <span className="isolate min-w-0 shrink-0 font-semibold text-ink">{title}</span>
        {showsSubject && <SubjectText action={action} subject={v.subject} />}
        {line.locations && <PlaceChips places={line.locations} skip={showsSubject ? v.subject : undefined} />}
      </>;
  const icon = <StepIcon colour={stepColour(action, line.status)} action={action} />;
  const tail = <>
    {took !== undefined && <span className="flex-none text-xs text-muted tabular-nums @max-[22rem]/steps:hidden" data-took>{preciseDuration(took)}</span>}
    {status && <CallMark status={status} />}
  </>;
  const failedBox = failedOutput && line.output !== undefined
    ? <div className={`${UNDER} tool-output-failed px-3 py-2`}><OutputBlock text={line.output} cut={line.outputCut} failed /></div>
    : null;
  if (v.details.length === 0 && !v.raw && !d && !(line.output && !failedOutput)) {
    return <li className="min-w-0" data-status={status}><div className={ROW} title={fullStamp(line.atMs)}>{icon}{heading}<span className="flex-1" />{tail}</div>{failedBox}</li>;
  }
  // One element per call carries its status (the row, or its fold): the chat's own checks count calls that way.
  return (
    <li className="min-w-0">
      <details className="group" open={(d && d.lines.length <= 24) || runOpen ? true : undefined} data-diff-path={diff?.path} data-status={status}>
        <summary className={`${ROW} cursor-pointer list-none rounded-s hover:bg-surface-2 [&::-webkit-details-marker]:hidden`} title={fullStamp(line.atMs)}>
          {icon}{heading}
          <span className="flex-1" />
          {/* On the narrowest card the counts give way (the change under the row shows them); the mark never does. */}
          {d && <span className="flex-none @max-[16rem]/steps:hidden"><Counts added={d.added} removed={d.removed} /></span>}
          {tail}
          <Icon name="chevron" className={CHEVRON} />
        </summary>
        {d && diff ? <div className={`${UNDER} border border-(--chat-edge)`}><DiffLines lines={d.lines} fallback={diff.text} /></div> : (
          <div className={`${UNDER} border border-(--chat-edge) bg-surface-0 px-3 py-2`}>
            {v.raw ? <pre dir="ltr" className="m-0 max-h-60 overflow-auto font-mono text-xs break-all whitespace-pre-wrap">{visible(v.raw)}</pre> : <>
              {action === 'run' && v.subject && <pre dir="ltr" className="m-0 mb-2 max-h-52 overflow-auto font-mono text-xs leading-6 break-all whitespace-pre-wrap text-muted"><span aria-hidden className="select-none">$ </span>{visible(v.subject)}</pre>}
              {line.output && !failedOutput && <div className={v.details.length ? 'mb-2 border-b border-(--chat-edge) pb-2' : ''}><OutputBlock text={line.output} cut={line.outputCut} /></div>}
              <dl dir="ltr" className="m-0 grid max-h-72 grid-cols-[max-content_minmax(0,1fr)] gap-x-3 gap-y-1 overflow-auto font-mono text-xs">
                {v.name && <div className="contents" data-tool-name>
                  <dt className="font-sans text-muted">{t('tool-name')}</dt>
                  <dd className="m-0 break-words">{visible(v.name)}</dd>
                </div>}
                {v.details.map(([k, val], i) => <div key={i} className="contents">
                  <dt className="text-muted">{visible(k)}</dt>
                  <dd className="m-0 break-words whitespace-pre-wrap">{visible(val)}</dd>
                </div>)}
              </dl>
            </>}
          </div>
        )}
      </details>
      {failedBox}
    </li>
  );
});

type StepItem = { line: ChatLine; action: ToolAction; diff?: ChatLine; subject: string };
// ADR-0138: reads in a row that finished are one row, "Read 3 files" with a chip per file; opened, each read is its own row again (its
// input, its time and mark). A read that failed, runs or waits is never folded in (`foldReads`).
const SHOWN_READS = 3;
const ReadsRow = memo(function ReadsRow({ items, ended }: { items: StepItem[]; ended: boolean }) {
  useLanguage();
  const took = items.reduce<number | undefined>((n, i) => { const ms = callMs(i.line); return ms === undefined ? n : (n ?? 0) + ms; }, undefined);
  const done = items.every((i) => i.line.status === 'completed');
  const names = items.map((i) => i.subject).filter((n) => n);
  return (
    <li className="min-w-0" data-reads={items.length}>
      <details className="group/reads">
        <summary className={`${ROW} cursor-pointer list-none rounded-s hover:bg-surface-2 [&::-webkit-details-marker]:hidden`}>
          <StepIcon colour="read" action="read" />
          <span className="flex-none font-semibold text-ink">{t('chat-act-read', { count: items.length })}</span>
          <span className="flex min-w-0 gap-1.5 overflow-hidden max-md:hidden">
            {names.slice(0, SHOWN_READS).map((n, i) => <code key={i} dir="ltr" title={visible(n)} data-place className="min-w-0 max-w-40 truncate rounded-xs border border-(--chat-edge) bg-surface-2 px-2 py-0.5 font-mono text-xs text-muted">{visible(pathParts(n).base)}</code>)}
            {names.length > SHOWN_READS && <span className="flex-none self-center text-xs text-muted">+{names.length - SHOWN_READS}</span>}
          </span>
          <span className="flex-1" />
          {took !== undefined && <span className="flex-none text-xs text-muted tabular-nums @max-[22rem]/steps:hidden" data-took>{preciseDuration(took)}</span>}
          {done && <CallMark status="completed" />}
          <Icon name="chevron" className="size-3 flex-none text-muted transition-transform motion-reduce:transition-none rtl:rotate-180 group-open/reads:rotate-90!" />
        </summary>
        <ol className="m-0 ms-8 list-none p-0">{items.map((i) => <ToolStep key={i.line.id} line={i.line} diff={i.diff} ended={ended} />)}</ol>
      </details>
    </li>
  );
}, (a, b) => a.ended === b.ended && a.items.length === b.items.length && a.items.every((x, i) => x.line === b.items[i]?.line && x.diff === b.items[i]?.diff));

// Tool calls in a row are one card (ADR-0138): a header that says how many steps and, when the entries carry times, how long they took, a
// red pill when calls failed, then what kinds; under it a strip with one segment per step in its colour; then the steps on a timeline.
// `open` is only where a group starts (the newest when it appears): afterwards the reader owns the fold, so a newer group arriving never
// folds one under them. A flag is the agent's own state (it waits on you, or ended with an error) on its newest group: a group that was
// flagged opens and stays open, and is never hidden in a fold meanwhile.
// The kinds the group's line always names; the rest are named too where the card is wide enough, and counted ("+2") where it is not.
const SHOWN_KINDS = 3;
// `ended` (#908): the turn of this group is over, so a call in it that still says it runs is drawn stopped and nothing spins.
export const ToolSteps = memo(function ToolSteps({ lines, running = false, ended = false, flag, open = false, diffs }: { lines: ChatLine[]; running?: boolean; ended?: boolean; flag?: GroupFlag; open?: boolean; diffs?: ReadonlyMap<number, ChatLine> }) {
  useLanguage();
  const sum = useMemo(() => stepsSummary(lines), [lines]);
  const items = useMemo(() => lines.map((l): StepItem => { const v = toolView(l.text); return { line: l, action: actionOf(l, v.action), diff: diffs?.get(l.id), subject: v.subject }; }), [lines, diffs]);
  const rows = useMemo(() => foldReads(items), [items]);
  // With the node's per-call status (ADR-0090) the spinner follows the calls themselves; without it, the agent's own state.
  const rich = lines.some((l) => l.status !== undefined);
  const spinning = rich ? !ended && lines.some((l) => l.status === 'in_progress') : running;
  const failed = lines.filter((l) => l.status === 'failed').length;
  // A kind's calls that still run say so in the present tense, with the window's words for what an agent is doing now (ADR-0161's
  // activity line), and only its finished ones in the past tense: "Read 2 files · Running a command" (t-11614 F9). Without the node's
  // per-call status only the last call can be the running one; a group whose turn is over runs nothing.
  const runningIds = useMemo(() => new Set(ended ? [] : rich ? lines.filter((l) => l.status === 'in_progress').map((l) => l.id) : running && lines.length ? [lines[lines.length - 1]?.id] : []), [lines, rich, running, ended]);
  const kinds = useMemo(() => sum.actions.flatMap((a) => {
    const now = items.filter((i) => i.action === a.action && runningIds.has(i.line.id)).length;
    const done = a.count - now;
    return [...(done > 0 ? [t(`chat-act-${a.action}`, { count: done })] : []), ...(now > 0 ? [t(`activity-${a.action}-none`)] : [])];
  }), [sum, items, runningIds]);
  const more = kinds.length - SHOWN_KINDS;
  // Uncontrolled after the first draw: `open` is read once, and a flag keeps the group open from the moment it is set.
  const [start] = useState(open);
  const [flagged, setFlagged] = useState(!!flag);
  if (flag && !flagged) setFlagged(true);
  const row = (r: StepRow<StepItem>) => (r.kind === 'reads'
    ? <ReadsRow key={`r${r.items[0]?.line.id}`} items={r.items} ended={ended} />
    : <ToolStep key={r.item.line.id} line={r.item.line} diff={r.item.diff} ended={ended} />);
  return (
    <details open={start || flagged || flag ? true : undefined} className={`@container/steps group/steps max-w-3xl overflow-hidden rounded-m border bg-surface-1 ${flag === 'needs-you' ? 'border-needs-you/70' : flag ? 'border-danger/70' : 'border-(--chat-edge)'}`} data-steps={sum.total} data-flag={flag}>
      <summary className="grid min-w-0 pointer-coarse:min-h-11 cursor-pointer list-none content-center gap-1.5 px-3 pt-2 pb-1.5 text-xs text-muted hover:text-ink group-open/steps:border-b group-open/steps:border-(--chat-edge) [&::-webkit-details-marker]:hidden" aria-label={`${t('chat-steps-open')}: ${t('chat-steps-count', { count: sum.total })}`}>
        <span className="flex min-h-5 pointer-coarse:min-h-8 min-w-0 items-center gap-2">
          <Icon name="chevron" className="size-3 flex-none text-muted transition-transform motion-reduce:transition-none rtl:rotate-180 group-open/steps:rotate-90!" />
          <span className="flex-none text-ink">{t('chat-steps-count', { count: sum.total })}{sum.spanMs ? ` · ${preciseDuration(sum.spanMs)}` : ''}</span>
          {spinning && !flag && <span role="img" aria-label={t('chat-working')} className="size-3.5 flex-none animate-spin rounded-full border-2 border-line border-t-working motion-reduce:animate-none" />}
          {failed > 0 && <span className="inline-flex h-5 flex-none items-center gap-1 rounded-full border border-(--line-danger) bg-tint-danger px-2 font-medium text-danger" data-failed-pill><Icon name="close" className="size-3" />{t('chat-steps-failed-pill', { count: failed })}</span>}
          <span className="min-w-0 flex-1 truncate" data-kinds>{kinds.slice(0, SHOWN_KINDS).join(' · ')}{kinds.slice(SHOWN_KINDS).map((k) => <span key={k} className="@max-[36rem]/steps:hidden">{` · ${k}`}</span>)}{more > 0 ? <span className="hidden @max-[36rem]/steps:inline">{` · +${more}`}</span> : null}{sum.last ? <span className="max-md:hidden group-open/steps:hidden" data-last>{` — ${visible(sum.last)}`}</span> : null}</span>
          {/* A failed call is said by the pill; the words stay for the agent's own state, and for a failed group whose calls carry no status. */}
          {flag && (flag !== 'call-failed' || failed === 0) && <span className={`flex flex-none items-center gap-1 text-xs font-medium ${flag === 'needs-you' ? 'text-needs-you' : 'text-danger'}`}><Icon name="warn" className="size-3" /><span className="@max-[22rem]/steps:sr-only">{flag === 'call-failed' ? t('chat-steps-call-failed', { count: 1 }) : t(flag === 'failed' ? 'chat-steps-failed' : 'chat-steps-needs-you')}</span></span>}
        </span>
        <span aria-hidden className="flex max-w-full gap-0.5" data-strip>
          {items.map((i) => <span key={i.line.id} className={`step-seg min-w-0.5 max-w-7 flex-1 ${COLOUR[stepColour(i.action, i.line.status)]}`} />)}
        </span>
      </summary>
      <ol className="relative m-0 grid list-none grid-cols-1 p-0 py-1 before:absolute before:start-[1.4375rem] before:top-4 before:bottom-4 before:w-px before:bg-line-strong">
        {rows.map(row)}
      </ol>
    </details>
  );
  // An entry that changed in place is a new object under the same id (ADR-0090): compare the lines themselves, not only how many, and an
  // edit's diff per line (audit F256): a diff updated in place draws again.
}, (a, b) => a.running === b.running && a.ended === b.ended && a.flag === b.flag && a.lines.length === b.lines.length && a.lines.every((l, i) => l === b.lines[i] && a.diffs?.get(l.id) === b.diffs?.get(l.id)) && (a.diffs?.size ?? 0) === (b.diffs?.size ?? 0));

// A file the agent changed that no step claimed: a card with its name and how much changed, the lines numbered and coloured; a long
// change starts folded.
const DiffEntry = memo(function DiffEntry({ line }: { line: ChatLine }) {
  useLanguage();
  const d = useMemo(() => parseHunks(line.text), [line.text]);
  const cut = line.path.replace(/\\/g, '/').lastIndexOf('/');
  const name = line.path.slice(cut + 1);
  const dir = cut > 0 ? line.path.slice(0, cut + 1) : '';
  return (
    <details open={d.lines.length <= 24} className="group max-w-3xl overflow-hidden rounded-m border border-(--chat-edge) bg-surface-1" data-diff-path={line.path}>
      <summary className="flex min-h-9 pointer-coarse:min-h-11 min-w-0 cursor-pointer list-none items-center gap-2.5 px-3 py-1.5 text-[0.8125rem] hover:bg-surface-2 [&::-webkit-details-marker]:hidden" title={fullStamp(line.atMs)}>
        <span aria-hidden className="grid size-5.5 flex-none place-items-center rounded-xs border border-(--chat-edge) bg-surface-2 text-accent"><Icon name="pencil" className="size-3.5" /></span>
        <span dir="ltr" className="min-w-0 flex-1 truncate font-mono text-xs"><span className="text-muted">{visible(dir)}</span><span className="font-semibold text-ink">{visible(name)}</span></span>
        <Counts added={d.added} removed={d.removed} />
        <Icon name="chevron" className={CHEVRON} />
      </summary>
      <div className="border-t border-(--chat-edge)"><DiffLines lines={d.lines} fallback={line.text} /></div>
    </details>
  );
});

// The files this conversation changed, in one place: the count and totals, each file once as a chip (a click goes to its change in the
// conversation), and the way into the review screen when the window has one.
const SHOWN_FILES = 6;
export function FilesChanged({ lines, onGo, onReview }: { lines: readonly ChatLine[]; onGo?: (path: string) => void; onReview?: () => void }) {
  const files = useMemo(() => changedFiles(lines), [lines]);
  if (files.length === 0) return null;
  const added = files.reduce((n, f) => n + f.added, 0);
  const removed = files.reduce((n, f) => n + f.removed, 0);
  const base = (p: string) => p.slice(p.replace(/\\/g, '/').lastIndexOf('/') + 1);
  return (
    <div className="flex w-full flex-none flex-wrap items-center gap-x-3 gap-y-2 rounded-m border border-(--chat-edge) bg-surface-1 px-3.5 py-2.5 pointer-coarse:gap-y-3" data-files-changed>
      <Icon name="diff" className="size-4 flex-none text-muted" />
      <b className="font-semibold text-ink">{t('chat-files-title', { count: files.length })}</b>
      <Counts added={added} removed={removed} />
      <ul className="m-0 flex min-w-0 list-none flex-wrap gap-1.5 p-0 pointer-coarse:gap-y-5">
        {files.slice(0, SHOWN_FILES).map((f) => <li key={f.path} className="min-w-0">
          <button type="button" dir="ltr" title={visible(f.path)} className="tap-target inline-flex h-6 max-w-full items-center rounded-xs border border-(--chat-edge) bg-surface-2 px-2 font-mono text-xs text-muted hover:text-ink" onClick={() => onGo?.(f.path)}>
            <span className="truncate">{visible(files.some((o) => o !== f && base(o.path) === base(f.path)) ? f.path : base(f.path))}</span>
          </button>
        </li>)}
        {files.length > SHOWN_FILES && <li className="muted self-center text-xs">{t('chat-files-more', { count: files.length - SHOWN_FILES })}</li>}
      </ul>
      <span className="flex-1" />
      {onReview && <button type="button" className="button px-3 py-1 text-[0.8125rem]" onClick={onReview}>{t('chat-review-changes')}</button>}
    </div>
  );
}

/** What the plan strip says (t-11614 F10): the latest plan's progress and the step in hand, while it has steps not done; undefined when
 *  there is no plan, the node reports no step status, or every step is done. */
export function planStrip(lines: readonly ChatLine[]): { done: number; total: number; step?: string } | undefined {
  let plan: ChatLine | undefined;
  for (let i = lines.length - 1; i >= 0 && !plan; i--) { const l = lines[i]; if (l?.role === 'agent' && l.kind === 'plan') plan = l; }
  if (!plan) return undefined;
  const steps = planSteps(plan);
  const status = steps.map((s) => s.status);
  const progress = planProgress(status);
  if (!progress || progress.done === progress.total) return undefined;
  const at = currentStep(status);
  return { done: progress.done, total: progress.total, ...(at !== undefined && steps[at] ? { step: steps[at].text } : {}) };
}

// One quiet line right above the composer while the latest plan has steps not done (t-11614 F10): "Plan · 1 of 2 done · fix the bug".
// Pressing it takes the reader to the plan's card. It goes when every step is done, or a minute after the agent's turn ended; a
// conversation opened with no turn running shows none (when that turn ended is not known here).
export function PlanStrip({ lines, turnOver, onGo, log }: { lines: readonly ChatLine[]; turnOver: boolean; onGo: () => void; log?: RefObject<HTMLElement | null> }) {
  const strip = useMemo(() => planStrip(lines), [lines]);
  const [stale, setStale] = useState(turnOver);
  useEffect(() => {
    if (!turnOver) { setStale(false); return; }
    const timer = setTimeout(() => setStale(true), 60_000);
    return () => clearTimeout(timer);
  }, [turnOver]);
  // agent-272's N2: while the plan's own card is whole on screen the strip would only repeat it, so it steps aside. Hiding it makes the
  // log taller, which keeps the card in view, so the two never take turns.
  const [cardShown, setCardShown] = useState(false);
  useEffect(() => {
    const root = log?.current;
    const card = [...(root?.querySelectorAll<HTMLElement>('[data-plan]') ?? [])].pop();
    if (!root || !card || typeof IntersectionObserver !== 'function') { setCardShown(false); return; }
    const watch = new IntersectionObserver((entries) => {
      const last = entries[entries.length - 1];
      if (last) setCardShown(last.isIntersecting && last.intersectionRatio >= 0.98);
    }, { root, threshold: [0, 0.98] });
    watch.observe(card);
    return () => watch.disconnect();
  }, [log, lines]);
  if (!strip || stale || cardShown) return null;
  const progress = t('chat-plan-progress', { done: strip.done, total: strip.total });
  return (
    <button type="button" onClick={onGo} aria-label={strip.step ? t('chat-plan-show-step', { done: strip.done, total: strip.total, step: visible(strip.step) }) : t('chat-plan-show', { done: strip.done, total: strip.total })} className="mx-auto flex h-7 w-full max-w-(--chat-column) min-w-0 items-center gap-2 rounded-s px-1 text-start text-xs text-muted transition-colors duration-150 hover:bg-surface-2 hover:text-ink pointer-coarse:min-h-11" data-plan-strip>
      <Icon name="board" className="size-3.5 flex-none" />
      {/* One run of text, so the dot has one space each side (as in every " · " line) and the step's end is what truncates. */}
      <span className="min-w-0 truncate">
        {`${t('chat-plan-label')} · ${progress}`}
        {strip.step && <>{' · '}<bdi className="text-ink">{visible(strip.step)}</bdi></>}
      </span>
    </button>
  );
}

// An empty conversation (t-11614 F12): centred in the log, the agent's avatar, "Tell {name} what to do", and up to three of the commands
// the agent itself offers (never invented ones) as chips that put "/command " in the box and focus it; nothing is sent. With none, the
// title alone. `note` is the line an older node's agent keeps under it (it works through requests, not a terminal).
export function EmptyChat({ name, accent, kind, commands, onPick, note }: { name: string; accent?: string; kind?: string; commands: readonly CommandModel[]; onPick: (c: CommandModel) => void; note?: string }) {
  return (
    <div className="m-auto flex max-w-md flex-col items-center gap-2 py-8 text-center" data-chat-empty>
      <AgentAvatar size="l" accent={accent ?? 'var(--agent-slate)'} kind={kind || name} />
      <p className="m-0 text-sm text-ink">{t('chat-empty-title', { name: visible(name) })}</p>
      {note && <p className="m-0 text-xs text-muted">{note}</p>}
      {commands.length > 0 && (
        <div className="flex flex-wrap justify-center gap-1.5" data-chat-empty-commands>
          {commands.slice(0, 3).map((c) => <button key={c.name} type="button" className="ide-chip h-7 font-mono hover:border-accent" onClick={() => onPick(c)} title={c.description || undefined}>{applyCommand('', 0, c).text.trim()}</button>)}
        </div>
      )}
    </div>
  );
}

// The agent's plan as a card with a checklist. Agents send the whole plan again each time it changes: the latest is shown, earlier copies
// stay folded. The node keeps the steps' text only (no done or not done), so by default every step is a plain numbered row and no
// progress bar is drawn: `status` (one per step) turns on the ticks and the bar once the node reports it (ADR-0090). Nothing is ever faked.
export function PlanCard({ steps, status, label }: { steps: readonly string[]; status?: readonly (StepStatus | undefined)[]; label: string }) {
  const progress = status ? planProgress(status) : undefined;
  // The step being worked on: marked for a screen reader (`aria-current`) and in weight, as well as by its dot.
  const now = status ? currentStep(status) : undefined;
  return (
    <div className="isolate max-w-3xl rounded-m border border-(--chat-edge) bg-surface-1 px-3.5 py-3 text-[0.8125rem]" data-plan>
      <div className="mb-2 flex items-center gap-2 font-semibold text-ink">
        <Icon name="board" className="size-4 text-accent" />{label}
        {progress && <small className="text-xs font-normal text-muted">{t('chat-plan-progress', { done: progress.done, total: progress.total })}</small>}
      </div>
      {progress && <div role="progressbar" aria-label={t('chat-plan-label')} aria-valuemin={0} aria-valuemax={100} aria-valuenow={progress.percent} className="mb-2.5 h-1 overflow-hidden rounded-full bg-surface-2"><div className="h-full rounded-full bg-finished" style={{ width: `${progress.percent}%` }} /></div>}
      <ol className="m-0 grid list-none gap-1.5 p-0">{steps.map((p, i) => {
        const s = status?.[i];
        return (
          <li key={i} aria-current={now === i ? 'step' : undefined} className={`flex items-start gap-2.5 ${s === 'completed' ? 'text-muted line-through' : s === 'in_progress' ? 'font-medium text-ink' : now === i ? 'font-medium text-ink' : s ? 'text-muted' : ''}`} data-status={s} data-current={now === i ? '' : undefined}>
            <span aria-hidden className={`mt-px grid size-5 flex-none place-items-center rounded-xs border text-xs ${s === 'completed' ? 'border-finished bg-finished text-on-accent' : s === 'in_progress' ? 'border-working text-working' : 'border-line bg-surface-0 text-muted'}`}>
              {s === 'completed' ? <Icon name="check" className="size-3" /> : s === 'in_progress' ? <span className="size-1.5 rounded-full bg-working" /> : s ? null : i + 1}
            </span>
            <span className="min-w-0 break-words"><Inlines parts={inlineTitle(p)} /></span>
          </li>
        );
      })}</ol>
    </div>
  );
}

// A plan: the node's steps with their status when it sends them (ADR-0090: a tick for done, a dot for the step in hand, a bar for how
// far), the joined lines of an old node otherwise. The same entry is sent again each time a step changes, and replaces this one.
const PlanEntry = memo(function PlanEntry({ line, latest }: { line: ChatLine; latest: boolean }) {
  useLanguage();
  const list = planSteps(line);
  const steps = list.map((s) => s.text);
  const status = list.some((s) => s.status !== undefined) ? list.map((s) => s.status) : undefined;
  if (!latest) {
    return (
      <details className="max-w-3xl text-xs text-muted">
        <summary className="cursor-pointer pointer-coarse:py-3.5">{t('chat-plan-earlier', { count: steps.length })}</summary>
        <div className="mt-1 ps-1"><PlanCard steps={steps} status={status} label={t('chat-plan-steps', { count: steps.length })} /></div>
      </details>
    );
  }
  return <div title={fullStamp(line.atMs)}><PlanCard steps={steps} status={status} label={t('chat-plan-steps', { count: steps.length })} /></div>;
});

// A request the agent made for permission, as a record in the conversation (ADR-0090). It is a VIEW of the approval: it says how that
// stands and never answers it; Allow and Deny stay in the pinned bar. While it waits, "Show the request" takes the reader there.
const OUTCOME_ICON: Record<NonNullable<ChatLine['outcome']>, IconName> = { pending: 'lock', approved: 'check', denied: 'close', cancelled: 'step' };
const OUTCOME_TONE: Record<NonNullable<ChatLine['outcome']>, string> = { pending: 'text-needs-you', approved: 'text-finished', denied: 'text-removed', cancelled: 'text-muted' };
// The pinned card or the shell announces the pending request. Keep its record browsable and still announce the outcome.
const PermissionRecord = memo(function PermissionRecord({ line, onShow }: { line: ChatLine; onShow?: () => void }) {
  useLanguage();
  const outcome = line.outcome ?? 'pending';
  return (
    <div role="note" aria-live={outcome === 'pending' && onShow ? 'off' : undefined} className={`flex max-w-3xl flex-wrap items-center gap-x-2.5 gap-y-1 rounded-m border px-3 py-1.5 text-[0.8125rem] ${outcome === 'pending' ? 'border-(--line-needs) bg-tint-needs' : 'border-(--chat-edge) bg-surface-1'}`} data-permission={outcome} title={fullStamp(line.atMs)}>
      <span aria-hidden className={`grid size-5 flex-none place-items-center ${OUTCOME_TONE[outcome]}`}><Icon name={OUTCOME_ICON[outcome]} className="size-3.5" /></span>
      <span className="min-w-0 flex-1 break-words">
        {/* ADR-0101: an approval answered "always" says so (the agent remembers it). */}
        <span className="font-medium text-ink">{outcome === 'approved' && line.always ? t(alwaysText('permission-approved-always')) : t(`permission-${outcome}`)}</span>
        {line.text && <> <code dir="ltr" className="rounded-xs border border-line bg-surface-2 px-1.5 py-0.5 font-mono text-xs text-muted">{visible(line.text)}</code></>}
      </span>
      {outcome === 'pending' && onShow && <button type="button" className="tap-target text-xs text-muted underline underline-offset-2 hover:text-ink" onClick={onShow}>{t('permission-show')}</button>}
    </div>
  );
});

// Where the day changes: a line with the date, in the reader's own format.
const DateRule = memo(function DateRule({ atMs }: { atMs: number }) {
  const label = new Date(atMs).toLocaleDateString(useLanguage(), { weekday: 'long', month: 'long', day: 'numeric' });
  return <div role="separator" aria-label={label} className="flex items-center gap-3 py-1 text-xs text-muted"><span className="h-px flex-1 bg-line" /><span>{label}</span><span className="h-px flex-1 bg-line" /></div>;
});

export function Item({ item, running, ended, flag, open, diffs, notice, queued, onShowRequest }: { item: TranscriptItem; running?: boolean; ended?: boolean; flag?: GroupFlag; open?: boolean; diffs?: ReadonlyMap<number, ChatLine>; notice: (l: ChatLine) => ReactNode; queued?: 'waiting' | 'not-sent'; onShowRequest?: () => void }) {
  switch (item.kind) {
    case 'date': return <DateRule atMs={item.atMs} />;
    case 'user': return <UserText line={item.line} state={queued} />;
    case 'reply': return <Reply text={item.text} atMs={item.atMs} />;
    case 'thought': return <Thought text={item.text} seconds={Math.round((item.endMs - item.atMs) / 1000)} live={running} />;
    case 'permission': return <PermissionRecord line={item.line} onShow={onShowRequest} />;
    case 'steps': return <ToolSteps lines={item.lines} running={running} ended={ended} flag={flag} open={open} diffs={diffs} />;
    case 'plan': return <PlanEntry line={item.line} latest={item.latest} />;
    case 'diff': return <DiffEntry line={item.line} />;
    case 'notice': return <>{notice(item.line)}</>;
  }
}
