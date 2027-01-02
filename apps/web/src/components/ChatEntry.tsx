import { AgentAvatar } from './kit';
import { writeClipboardText } from '../net/clipboard';
import { TaskRefText } from './TaskRef';
import { createContext, memo, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode, type RefObject, type MouseEvent as ReactMouseEvent } from 'react';
import { getLanguage, t } from '../i18n';
import { useLanguage } from '../useLanguage';
import type { CallStatus, ChatLine } from '../net/chat';
import { SentImages } from './ChatImages';
import { hunkName, parseHunks } from '../net/diff';
import { blocks, inlines, type Block, type Inline, type Side } from '../net/markdown';
import { titleSays, toolView, type ToolAction } from '../net/tool';
import { actionOf, changedFiles, stepsSummary, type GroupFlag, type TranscriptItem, type WorkThought } from '../net/transcript';
import { changesInSight, callMs, currentStep, foldReads, outputTail, pathParts, planBars, planProgress, planSteps, stepColour, type StepColour, type StepRow, type StepStatus } from '../net/chatView';
import { duration, preciseDuration } from '../net/time';
import { useHighlightedCode } from '../highlight/useHighlight';
import { Icon, type IconName } from './Icon';
import { applyCommand } from '../net/slash';
import type { CommandModel } from '../model';
import { alwaysText } from '../net/always';
import { visible } from '../net/hidden';
import { visibleText } from '../net/untrustedText';

// How one conversation entry looks. Everything here was written by an agent or a person: it is drawn as React text, never as HTML
// (the one exception is the syntax highlighter's own output, which is escaped text inside <span class> tags).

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

// A box whose content can be wider or taller than it (a table, code): the keyboard reaches it, as a named group, only while there is something
// to scroll to (t-16191). Its size and its content's are watched, never read while drawing.
function ScrollBox({ label, className, children }: { label: string; className: string; children: ReactNode }) {
  const box = useRef<HTMLDivElement>(null);
  const [scrolls, setScrolls] = useState(false);
  useEffect(() => {
    const el = box.current;
    if (!el || typeof ResizeObserver === 'undefined') return;
    const watch = new ResizeObserver(() => setScrolls(el.scrollWidth > el.clientWidth + 1 || (getComputedStyle(el).overflowY !== 'hidden' && el.scrollHeight > el.clientHeight + 1)));
    watch.observe(el);
    if (el.firstElementChild) watch.observe(el.firstElementChild);
    return () => watch.disconnect();
  }, []);
  return <div ref={box} className={className} {...(scrolls ? { tabIndex: 0, role: 'group', 'aria-label': label } : {})} data-scroll-box>{children}</div>;
}

function CodeBlock({ lang, text }: { lang: string; text: string }) {
  const shown = visible(text);
  const html = useHighlightedCode(lang, shown);
  const [wrap, setWrap] = useState(false);
  const name = lang || t('chat-code');
  // A theme may still give code blocks a line of its own; without one they stand on their ground alone.
  return (
    <div className="overflow-hidden rounded-m border border-codeblock-line bg-codeblock text-codeblock-ink" data-code-block>
      <div className="flex h-8 items-center gap-2 ps-3 pe-1 text-xs text-muted pointer-coarse:h-11">
        <span className="min-w-0 flex-1 truncate font-mono">{name}</span>
        <button type="button" className="ide-iconbtn h-6 w-auto px-2 text-xs pointer-coarse:h-11" aria-pressed={wrap} onClick={() => setWrap((w) => !w)} data-wrap>{t('changes-wrap')}</button>
        <CopyButton text={text} />
      </div>
      <ScrollBox label={lang ? `${t('chat-code')}, ${lang}` : t('chat-code')} className="max-h-96 overflow-auto rounded-m">
        <pre dir="ltr" className={`m-0 px-3 pt-0.5 pb-3 font-mono text-xs leading-5 ${wrap ? 'wrap-anywhere whitespace-pre-wrap' : 'w-max min-w-full'}`}>
          {html ? <code dangerouslySetInnerHTML={{ __html: html }} /> : <code>{shown}</code>}
        </pre>
      </ScrollBox>
    </div>
  );
}

// A column's side as the agent wrote it: right is right in every language, so the numbers' last digits stand under one another.
const SIDE: Record<Side | 'none', string> = { none: 'text-start', left: 'text-left', center: 'text-center', right: 'text-right' };
// A right-aligned cell of a few words ("27,00 TL") is never broken in two; a sentence in such a column wraps as anywhere.
const SHORT_CELL = 24;
const isShort = (cell: readonly Inline[]): boolean => cell.reduce((n, part) => n + part.text.length, 0) <= SHORT_CELL;

function BlockView({ block }: { block: Block }) {
  switch (block.kind) {
    case 'heading': return <p className="m-0 mt-1 text-[0.9375rem] font-semibold text-ink"><Inlines parts={block.inlines} /></p>;
    case 'list': {
      const items = block.items.map((it, i) => <li key={i} className="break-words whitespace-pre-wrap"><Inlines parts={it} /></li>);
      return block.ordered ? <ol start={block.start} className="m-0 grid list-decimal grid-cols-1 gap-1 ps-5 marker:font-semibold marker:text-accent">{items}</ol> : <ul className="m-0 grid list-disc grid-cols-1 gap-1 ps-5 marker:text-muted">{items}</ul>;
    }
    case 'quote': return <blockquote className="m-0 rounded-m bg-surface-2 px-3.5 py-2.5 whitespace-pre-wrap text-ink"><Inlines parts={block.inlines} /></blockquote>;
    case 'code': return <CodeBlock lang={block.lang} text={block.text} />;
    case 'table': return block.head && block.rows ? (
      // A link in its last row reaches past it to a finger on a touch screen (#1073): that must not make the table scroll up and down.
      <ScrollBox label={t('chat-table')} className="overflow-x-auto pointer-coarse:overflow-y-hidden">
        <table className="w-full border-collapse text-start text-[0.8125rem] tabular-nums">
          <thead><tr>{block.head.map((c, i) => <th key={i} className={`border-b border-line py-1.5 pe-3.5 align-bottom text-xs font-semibold text-muted last:pe-0 ${SIDE[block.align?.[i] ?? 'none']}`}><Inlines parts={c} /></th>)}</tr></thead>
          <tbody>{block.rows.map((r, i) => <tr key={i} className="border-t border-line first:border-t-0">{r.map((c, j) => <td key={j} className={`py-2 pe-3.5 align-top last:pe-0 ${SIDE[block.align?.[j] ?? 'none']} ${block.align?.[j] === 'right' && isShort(c) ? 'whitespace-nowrap' : ''}`}><Inlines parts={c} /></td>)}</tr>)}</tbody>
        </table>
      </ScrollBox>
    ) : <ScrollBox label={t('chat-table')} className="overflow-x-auto"><pre dir="ltr" className="m-0 w-max min-w-full font-mono text-xs leading-5">{visible(block.text)}</pre></ScrollBox>;
    default: return <p className="m-0 break-words whitespace-pre-wrap"><Inlines parts={block.inlines} /></p>;
  }
}

function fullStamp(atMs: number): string | undefined {
  return atMs > 0 ? new Date(atMs).toLocaleString(getLanguage(), { dateStyle: 'medium', timeStyle: 'short' }) : undefined;
}
const clock = (atMs: number): string => new Date(atMs).toLocaleTimeString(getLanguage(), { hour: '2-digit', minute: '2-digit' });

// A message's foot (t-16001): Copy, when it was said and, under the last words of a finished turn, how long the turn took. With a mouse it
// shows on hover or when Copy has the keyboard; on a touch screen a press on the message shows it, and another hides it (a press on a link or
// a button, or one that selects words, is not such a press). A screen reader finds Copy either way.
function usePressed(): [boolean, (e: ReactMouseEvent) => void] {
  const [pressed, setPressed] = useState(false);
  return [pressed, (e) => {
    if (typeof matchMedia === 'undefined' || !matchMedia('(pointer: coarse)').matches) return;
    if ((e.target as Element).closest('a,button,summary,input,select,textarea,[role="button"]') || getSelection()?.toString()) return;
    setPressed((v) => !v);
  }];
}
const FOOT = 'flex h-6 items-center gap-2 text-xs text-muted opacity-0 transition-opacity duration-150 group-hover/msg:opacity-100 focus-within:opacity-100 motion-reduce:transition-none max-[11rem]:h-auto max-[11rem]:flex-wrap';
const footOf = (pressed: boolean): string => `${FOOT} ${pressed ? 'pointer-coarse:h-11 pointer-coarse:opacity-100' : 'pointer-coarse:sr-only pointer-coarse:focus-within:not-sr-only'}`;

// What the agent said, with the Markdown it writes drawn as such. It grows in place while it streams: the parsed blocks of text that did
// not change keep their elements, so nothing above the end moves or flickers. `last`: the last words of a turn that is over; its foot has a
// row of its own, any other reply's lies over its top corner (so the room between two of them stays the same).
const Reply = memo(function Reply({ id, text, atMs, last = false, tookMs }: { id: string; text: string; atMs: number; last?: boolean; tookMs?: number }) {
  useLanguage();
  const parsed = useMemo(() => blocks(text), [text]);
  const [pressed, press] = usePressed();
  return (
    <div className="chat-agent group/msg relative isolate max-w-3xl" title={fullStamp(atMs)} data-role="agent" data-line={id.slice(1)} onClick={press}>
      <span className="sr-only">{t('chat-agent')}: </span>
      <div className="grid grid-cols-1 gap-2 leading-relaxed">{parsed.map((b, i) => <BlockView key={i} block={b} />)}</div>
      <div className={`${footOf(pressed)} ${last ? 'mt-1' : `absolute end-0 top-0 rounded-s bg-surface-0 ps-2 ${pressed ? 'pointer-coarse:static' : ''}`}`} data-reply-foot>
        <CopyButton text={text} label="chat-copy-reply" />
        {atMs > 0 && <span>{clock(atMs)}</span>}
        {tookMs !== undefined && <span data-turn-took>{t('chat-turn-took', { time: preciseDuration(tookMs) })}</span>}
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

// How long this window has seen the call run ("4 s"), from its own clock (the node's start time is on another clock). A component of its own,
// so the tick redraws these words alone. Kept out of what a screen reader is told.
function Ran({ id, lead = '' }: { id: number; lead?: string }) {
  const seen = useRef({ id, at: Date.now() });
  if (seen.current.id !== id) seen.current = { id, at: Date.now() };
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    setNow(Date.now());
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, [id]);
  const ran = now - seen.current.at;
  return ran >= 1000 ? <span aria-hidden className="tabular-nums" data-working-time>{`${lead}${duration(ran)}`}</span> : null;
}

// The line at the end of the log while the agent works (t-11614 F11): the call it runs now in the window's words for what an agent is
// doing (ADR-0161), and how long since this window saw that call start ("Running a command · 12 s"); with no such call, "Working…". Its
// words are the status a screen reader hears, once per step. `drawn` (t-16001): the work line above shows the running step itself, so only
// the status is left here.
export function WorkingLine({ lines, drawn = false }: { lines: readonly ChatLine[]; drawn?: boolean }) {
  const call = runningCall(lines);
  const words = call ? t(`activity-${actionOf(call, toolView(call.text).action)}-none`) : t('chat-working');
  if (drawn && call) return <span className="sr-only" role="status" data-working-line="drawn">{words}</span>;
  return (
    <div className="flex min-w-0 items-center gap-2 text-[0.8125rem] text-muted" data-working-line>
      <Ring />
      {/* Words and seconds in one run of text, so the dot has one space each side, as in every " · " line. */}
      <span className="min-w-0 truncate">
        <span role="status">{words}</span>
        {call && <Ran id={call.id} lead=" · " />}
      </span>
    </div>
  );
}
const Ring = () => <span aria-hidden className="size-3.5 flex-none animate-spin rounded-full border-2 border-line border-t-working motion-reduce:animate-none" />;

// What a person said: a tinted bubble on the right, and under it, outside the bubble, one quiet row with its time and Copy (t-11614 F8),
// so a one-line prompt is a one-line bubble. The hover group spans both, so the row shows while the pointer is on either.
// ADR-0090: a prompt that waits behind the turn that runs says "Waiting", and one the node said it will not send says "Not sent"
// (`state`), under it; either way the bubble is drawn quieter, as what it is.
export const UserText = memo(function UserText({ line, state }: { line: ChatLine; state?: 'waiting' | 'not-sent' }) {
  useLanguage();
  // ADR-0199 Amendment B: a message of images with no words draws its images alone: no empty line under them, nothing to copy.
  const words = line.text !== '' || !line.images?.length;
  const [pressed, press] = usePressed();
  return (
    <div onClick={press} className="group/msg ms-auto flex max-w-[88%] flex-col items-end gap-1 max-md:max-w-full" data-user-message data-line={line.id}>
      <div className={`max-w-full rounded-l rounded-ee-xs border bg-personentry text-personentry-ink px-3.5 py-2.5 ${state ? 'border-dashed border-[var(--person-entries-line,var(--line-accent))] opacity-80' : 'border-personentry-line'}`} title={fullStamp(line.atMs)} data-role="user" data-queued={state}>
        {!words && <span className="sr-only">{t('chat-you')}: </span>}
        {line.images && <SentImages images={line.images} />}
        {words && <div className="break-words whitespace-pre-wrap"><span className="sr-only">{t('chat-you')}: </span>{visibleText(line.text)}</div>}
      </div>
      {/* Copy leads, so the time ends where the bubble ends. What the node says of the prompt is always in sight. */}
      <div className={`flex min-h-6 items-center justify-end gap-2 text-xs text-muted pointer-coarse:min-h-0 ${state ? '' : 'pointer-fine:-mb-4'}`} data-user-foot>
        <div className={footOf(pressed)}>
          {words && <CopyButton text={line.text} label="chat-copy-message" />}
          {line.atMs > 0 && <span>{clock(line.atMs)}</span>}
        </div>
        {state && <span className="ide-chip h-5 px-1.5">{t(state === 'waiting' ? 'chat-queued-mark' : 'chat-not-sent-mark')}</span>}
      </div>
    </div>
  );
});

// An agent's turn: everything it said and did after a message. The page's head says whose conversation it is, so the turn draws no name of its
// own (t-16001); a screen reader hears it as the section's.
export function Turn({ name, children }: { name: string; children: ReactNode }) {
  return <section className="flex min-w-0 flex-col gap-2.5" data-turn aria-label={visible(name)}>{children}</section>;
}

// A title in backticks is a command or a name: it is shown as code. Inline backticks become inline code.
function inlineTitle(title: string): Inline[] {
  return /^`[^`]+`$/.test(title) ? [{ kind: 'code', text: title.slice(1, -1) }] : inlines(title);
}

const CHEVRON = 'size-3 flex-none text-muted transition-transform motion-reduce:transition-none rtl:rotate-180 group-open:rotate-90!';

// The lines of a change: a hunk bar, then each line with its number; added and deleted lines say so by glyph and bar as well as colour.
// Where a change goes on elsewhere in its file (t-18414): the lines beside it carry their numbers, so the header's own are not said again.
// Before the first part stands nothing, between two a thin gap, with the function's name if the header has one. A header that cannot be read
// leaves its lines without numbers, so it is shown as it is.
function HunkGap({ header }: { header: string }) {
  const words = hunkName(header) ?? header;
  return words
    ? <div className="truncate bg-surface-2 ps-[3.75rem] pe-3.5 text-[0.75rem] text-muted" data-hunk>{visible(words)}</div>
    : <div role="separator" className="h-1.5 bg-surface-2" data-hunk />;
}

const DIFF_CAP = 200;
function DiffLines({ lines: given, fallback }: { lines: ReturnType<typeof parseHunks>['lines']; fallback: string }) {
  const all = given[0]?.kind === 'hunk' && hunkName(given[0].text) !== undefined ? given.slice(1) : given;
  const [full, setFull] = useState(false);
  const lines = full ? all : all.slice(0, DIFF_CAP);
  if (all.length === 0) return <pre dir="ltr" className="m-0 max-h-60 overflow-auto bg-surface-0 p-2 font-mono text-xs">{visible(fallback)}</pre>;
  return (
    <pre dir="ltr" className="m-0 max-h-80 overflow-auto bg-surface-0 font-mono text-xs leading-5">
      {lines.map((l, i) => l.kind === 'hunk'
        ? <HunkGap key={i} header={l.text} />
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

// A step's status on its line (t-16001): a done step needs no mark (a screen reader still hears it), a failed one says so in red, and one that
// runs, waits or was stopped keeps its mark.
function StatusWord({ status }: { status: ShownStatus }) {
  if (status === 'completed') return <span className="sr-only">{t(MARKS.completed)}</span>;
  if (status === 'failed') return <span className="flex-none text-xs font-semibold text-danger" data-step-failed>{t('chat-step-failed')}</span>;
  return <CallMark status={status} />;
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

const StepBar = ({ colour }: { colour: StepColour }) => <span aria-hidden className={`step-bar ${COLOUR[colour]}`} data-step-bar={colour} />;
// In a very narrow place, or with very large text, a step has two lines (t-18436): what was done with its result and its arrow, and under it
// what it was about (`ABOUT`, no box of its own anywhere else).
const ROW = 'flex min-h-7 pointer-coarse:min-h-11 min-w-0 items-center gap-2.5 py-0.5 text-[0.8125rem] @max-[14rem]/steps:flex-wrap @max-[14rem]/steps:gap-y-0';
const ABOUT = 'contents @max-[14rem]/steps:order-1 @max-[14rem]/steps:flex @max-[14rem]/steps:min-w-0 @max-[14rem]/steps:basis-full @max-[14rem]/steps:flex-wrap @max-[14rem]/steps:gap-x-2.5';
// Its result and its arrow go to the next line together or not at all.
const ENDS = 'contents @max-[14rem]/steps:ms-auto @max-[14rem]/steps:flex @max-[14rem]/steps:flex-none @max-[14rem]/steps:items-center @max-[14rem]/steps:gap-2.5';
// A step's verb has one width, so what the steps were about stands in one column.
const VERB = 'min-w-22 flex-none font-semibold text-ink @max-[16rem]/steps:min-w-0';
// What sits under a row, past its bar: an edit's change, a failed call's output, the folded input.
const UNDER = 'ms-3 mb-1.5 overflow-hidden rounded-m';

// One thing the agent did (ADR-0138 Amendment A): one line with a bar in its kind's colour, the verb and the file or command (or the agent's
// own title when it says more), and the full input folded underneath. An edit that has its diff shows the change under its row, unless the
// change stands under the work line (`inSight`); then the row only counts it.
// With the node's data (ADR-0090) the row also has the call's status mark, how long it took, the files it touched and, folded, what it
// printed; what a failed call printed is shown open under its row, on the red tint, whenever the call fails.
const ToolStep = memo(function ToolStep({ line, diff, inSight = false, ended = false, onOpened }: { line: ChatLine; diff?: ChatLine; inSight?: boolean; ended?: boolean; onOpened?: (id: number) => void }) {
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
        <span className={VERB}>{VERBS.has(action) ? verb : title}</span>
        <span className={ABOUT}>
          <SubjectText action={action} subject={v.subject} />
          {written !== undefined && <span className="flex-none text-xs text-muted tabular-nums" data-wrote-lines>{` · ${t('tool-wrote-lines', { count: lineCount(written) })}`}</span>}
          {line.locations && <PlaceChips places={line.locations} skip={v.subject} />}
        </span>
      </>
      : <>
        <span className={v.title ? "isolate min-w-0 shrink-0 font-semibold text-ink @max-[14rem]/steps:shrink" : `isolate ${VERB}`}>{title}</span>
        <span className={ABOUT}>
          {showsSubject && <SubjectText action={action} subject={v.subject} />}
          {line.locations && <PlaceChips places={line.locations} skip={showsSubject ? v.subject : undefined} />}
        </span>
      </>;
  const icon = <StepBar colour={stepColour(action, line.status)} />;
  const tail = <>
    {status && <StatusWord status={status} />}
    {took !== undefined && <span className="flex-none text-xs text-muted tabular-nums @max-[22rem]/steps:hidden" data-took>{preciseDuration(took)}</span>}
  </>;
  const shown = d && !inSight ? d : undefined;
  // The command stands above its output already, so it is not repeated among the call's inputs.
  const inputs = v.details.filter(([, val]) => action !== 'run' || val !== v.subject);
  const failedBox = failedOutput && line.output !== undefined
    ? <div className={`${UNDER} tool-output-failed px-3 py-2`}><OutputBlock text={line.output} cut={line.outputCut} failed /></div>
    : null;
  if (v.details.length === 0 && !v.raw && !shown && !(line.output && !failedOutput)) {
    return <li className="min-w-0" data-status={status}><div className={ROW} title={fullStamp(line.atMs)}>{icon}{heading}<span className="flex-1" />{tail}</div>{failedBox}</li>;
  }
  // One element per call carries its status (the row, or its fold): the chat's own checks count calls that way.
  return (
    <li className="min-w-0">
      <details className="group" open={(shown && shown.lines.length <= 24) || runOpen ? true : undefined} data-diff-path={shown && diff?.path} data-status={status} onToggle={onOpened && ((e) => { if (e.currentTarget.open) onOpened(line.id); })}>
        <summary className={`${ROW} cursor-pointer list-none rounded-s hover:bg-surface-2 [&::-webkit-details-marker]:hidden`} title={fullStamp(line.atMs)}>
          {icon}{heading}
          <span className="flex-1" />
          {/* On the narrowest card the counts give way (the change under the row shows them); the mark never does. */}
          {d && <span className="flex-none @max-[16rem]/steps:hidden"><Counts added={d.added} removed={d.removed} /></span>}
          <span className={ENDS}>
            {tail}
            <Icon name="chevron" className={`${CHEVRON} opacity-0 group-hover:opacity-100 group-focus-within:opacity-100 group-open:opacity-100 pointer-coarse:opacity-100`} />
          </span>
        </summary>
        {shown && diff ? <div className={UNDER}><DiffLines lines={shown.lines} fallback={diff.text} /></div> : (
          <div className={`${UNDER} bg-surface-1 px-3 py-2`}>
            {v.raw ? <pre dir="ltr" className="m-0 max-h-60 overflow-auto font-mono text-xs break-all whitespace-pre-wrap">{visible(v.raw)}</pre> : <>
              {action === 'run' && v.subject && <pre dir="ltr" className="m-0 mb-1.5 max-h-52 overflow-auto font-mono text-xs leading-6 break-all last:mb-0 whitespace-pre-wrap text-muted"><span aria-hidden className="select-none">$ </span>{visible(v.subject)}</pre>}
              {line.output && !failedOutput && <div className={inputs.length || v.name ? 'mb-2 border-b border-(--chat-edge) pb-2' : ''}><OutputBlock text={line.output} cut={line.outputCut} /></div>}
              <dl dir="ltr" className={`m-0 grid max-h-72 grid-cols-[max-content_minmax(0,1fr)] gap-x-3 gap-y-1 overflow-auto font-mono text-xs ${v.name || inputs.length ? '' : 'hidden'}`}>
                {v.name && <div className="contents" data-tool-name>
                  <dt className="font-sans text-muted">{t('tool-name')}</dt>
                  <dd className="m-0 break-words">{visible(v.name)}</dd>
                </div>}
                {inputs.map(([k, val], i) => <div key={i} className="contents">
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

type StepItem = { line: ChatLine; action: ToolAction; diff?: ChatLine; inSight?: boolean; subject: string };
// ADR-0138: reads in a row that finished are one row, "Read  3 files: a.ts, b.ts"; opened, each read is its own row again (its
// input, its time and mark). A read that failed, runs or waits is never folded in (`foldReads`).
const ReadsRow = memo(function ReadsRow({ items, ended }: { items: StepItem[]; ended: boolean }) {
  useLanguage();
  const took = items.reduce<number | undefined>((n, i) => { const ms = callMs(i.line); return ms === undefined ? n : (n ?? 0) + ms; }, undefined);
  const done = items.every((i) => i.line.status === 'completed');
  const names = items.map((i) => i.subject).filter((n) => n);
  return (
    <li className="min-w-0" data-reads={items.length}>
      <details className="group/reads">
        <summary className={`${ROW} cursor-pointer list-none rounded-s hover:bg-surface-2 [&::-webkit-details-marker]:hidden`}>
          <StepBar colour="read" />
          <span className={VERB}>{t('tool-did-read')}</span>
          <span className="min-w-0 truncate text-muted @max-[14rem]/steps:order-1 @max-[14rem]/steps:basis-full" title={names.map(visible).join('\n')} data-read-names>{t('chat-read-files', { count: items.length })}{names.length > 0 && <>: <code dir="ltr" className="font-mono text-xs">{names.map((n) => visible(pathParts(n).base)).join(', ')}</code></>}</span>
          <span className="flex-1" />
          {took !== undefined && <span className="flex-none text-xs text-muted tabular-nums @max-[22rem]/steps:hidden" data-took>{preciseDuration(took)}</span>}
          {done && <StatusWord status="completed" />}
          <Icon name="chevron" className="size-3 flex-none text-muted opacity-0 transition-transform group-hover/reads:opacity-100 group-focus-within/reads:opacity-100 group-open/reads:opacity-100 pointer-coarse:opacity-100 motion-reduce:transition-none rtl:rotate-180 group-open/reads:rotate-90!" />
        </summary>
        <ol className="m-0 ms-3 list-none p-0">{items.map((i) => <ToolStep key={i.line.id} line={i.line} diff={i.diff} ended={ended} />)}</ol>
      </details>
    </li>
  );
}, (a, b) => a.ended === b.ended && a.items.length === b.items.length && a.items.every((x, i) => x.line === b.items[i]?.line && x.diff === b.items[i]?.diff));

// What the agent thought, as one of its steps (ADR-0090): how long, and the words under it. The text is untrusted (a model wrote it): plain
// text, never HTML, and it goes nowhere else.
const secondsOf = (x: WorkThought): number => Math.round((x.endMs - x.atMs) / 1000);
const ThoughtStep = memo(function ThoughtStep({ thought }: { thought: WorkThought }) {
  useLanguage();
  const s = secondsOf(thought);
  return (
    <li className="min-w-0" data-thought="">
      <div className={ROW}><StepBar colour="plain" /><span className={VERB}>{t('chat-act-think')}</span><span className="flex-1" />{s > 0 && <span className="flex-none text-xs text-muted tabular-nums">{preciseDuration(s * 1000)}</span>}</div>
      <div className="ms-3 max-h-72 overflow-y-auto pb-1.5 text-[0.8125rem] break-words whitespace-pre-wrap text-muted">{visibleText(thought.text)}</div>
    </li>
  );
});

// The step that runs now, under the work line it belongs to (t-16001): what it is, on what, for how long, and the last line it printed.
function LiveStep({ item }: { item: StepItem }) {
  const said = item.line.output?.trimEnd().split('\n').pop()?.trim();
  return (
    <span className="grid min-w-0 gap-0.5 group-open/steps:hidden" data-live-step>
      <span className="flex min-h-6 min-w-0 items-center gap-2.5 @max-[14rem]/steps:flex-wrap @max-[14rem]/steps:gap-y-0"><Ring />
        <span className="flex-none text-ink">{t(`activity-${item.action}-none`)}</span>
        {item.subject && <code dir="ltr" className="min-w-0 truncate font-mono text-xs text-ink">{visible(ON_FILES.has(item.action) ? pathParts(item.subject).base : item.subject)}</code>}
        <span className="flex-none text-xs"><Ran id={item.line.id} /></span>
      </span>
      {said && <span dir="ltr" className="truncate ps-6 font-mono text-xs">{visible(said)}</span>}
    </span>
  );
}

// ADR-0138 Amendment A (t-16001): the calls in a row, and what the agent thought between them, are one line: a bar per step in its kind's
// colour, what was done in words, and in red how many failed, with the last line the last one printed. Pressed, it opens the steps, one line
// each. `open` is only where a group starts: afterwards the reader owns the fold. A flag is the agent's own state on its newest group: one that
// waits for the person, or ended with an error, opens by itself and stays open; a call that failed is said on the line and opens nothing.
// `ended` (#908): the turn of this group is over, so a call in it that still says it runs is drawn stopped and nothing spins. `live`: the group
// ends the log of an agent at work, so its running call is drawn as the step that runs now, not among the finished ones.
// `cards`: the changes of its edits that stand in sight under it.
const BARS = 24;
const NO_THOUGHTS: readonly WorkThought[] = [];
const NO_LINES: ChatLine[] = [];
type StepsProps = { lines: ChatLine[]; thoughts?: readonly WorkThought[]; running?: boolean; ended?: boolean; live?: boolean; flag?: GroupFlag; open?: boolean; diffs?: ReadonlyMap<number, ChatLine>; cards?: readonly ChatLine[] };
export const ToolSteps = memo(function ToolSteps({ lines, thoughts = NO_THOUGHTS, running = false, ended = false, live = false, flag, open = false, diffs, cards }: StepsProps) {
  const lang = useLanguage();
  const sum = useMemo(() => stepsSummary(lines), [lines]);
  const items = useMemo(() => lines.map((l): StepItem => { const v = toolView(l.text); const diff = diffs?.get(l.id); return { line: l, action: actionOf(l, v.action), diff, inSight: !!diff && !!cards?.includes(diff), subject: v.subject }; }), [lines, diffs, cards]);
  // With the node's per-call status (ADR-0090) what runs is read from the calls themselves; without it, from the agent's own state.
  const rich = lines.some((l) => l.status !== undefined);
  const opens = flag !== undefined && flag !== 'call-failed';
  const inside = items.filter((i) => i.diff && !i.inSight).length;
  const spinning = rich ? !ended && lines.some((l) => l.status === 'in_progress') : running;
  const failed = lines.filter((l) => l.status === 'failed').length;
  const now = live && rich && !ended && !opens ? [...items].reverse().find((i) => i.line.status === 'in_progress') : undefined;
  // What the last failed call printed last, unless another call finished after it (then it is history, inside the fold).
  const lastDone = [...lines].reverse().find((l) => l.status === 'failed' || l.status === 'completed');
  const said = lastDone?.status === 'failed' ? lastDone.output?.trimEnd().split('\n').pop()?.trim() : undefined;
  // A kind's calls that still run say so in the present tense, with the window's words for what an agent is doing now (ADR-0161's
  // activity line), and only its finished ones in the past tense: "Read 2 files, running a command" (t-11614 F9). Without the node's
  // per-call status only the last call can be the running one; a group whose turn is over runs nothing.
  const kinds = useMemo(() => {
    const runs = new Set(ended ? [] : rich ? lines.filter((l) => l.status === 'in_progress').map((l) => l.id) : running && lines.length ? [lines[lines.length - 1]?.id] : []);
    const words = sum.actions.flatMap((a) => {
      const on = items.filter((i) => i.action === a.action && runs.has(i.line.id));
      const done = a.count - on.length;
      return [...(done > 0 ? [t(`chat-act-${a.action}`, { count: done })] : []), ...(on.some((i) => i.line.id !== now?.line.id) ? [t(`activity-${a.action}-none`)] : [])];
    });
    const thought = thoughts.length && !lines.some((l, i) => items[i]?.action === 'think' && l.status !== 'in_progress') ? [t('chat-act-think')] : [];
    return [...thought, ...words];
  }, [sum, items, lines, thoughts, rich, running, ended, now, lang]);
  const alone = lines.length === 0 ? thoughts.reduce((n, x) => n + secondsOf(x), 0) : 0;
  const text = lines.length === 0
    ? running ? t('chat-thinking') : alone > 0 ? t('chat-thought-for', { time: preciseDuration(alone * 1000) }) : t('chat-act-think')
    : kinds.map((k, i) => (i ? k.charAt(0).toLocaleLowerCase(lang) + k.slice(1) : k)).join(', ');
  // The single reads the reader opened stay rows of their own.
  const [kept, setKept] = useState<ReadonlySet<number>>(() => new Set());
  const keep = useCallback((id: number) => setKept((k) => (k.has(id) ? k : new Set(k).add(id))), []);
  // The steps in the order they happened: a thought stands before the call it led to, and breaks a run of reads.
  const rows = useMemo(() => {
    const out: ReactNode[] = [];
    let from = 0;
    const calls = (to: number) => { for (const r of foldReads(items.slice(from, to), (i) => kept.has(i.line.id))) out.push(r.kind === 'reads'
      ? <ReadsRow key={`r${r.items[0]?.line.id}`} items={r.items} ended={ended} />
      : <ToolStep key={r.item.line.id} line={r.item.line} diff={r.item.diff} inSight={r.item.inSight} ended={ended} onOpened={r.item.action === 'read' ? keep : undefined} />); from = to; };
    for (const x of thoughts) { calls(x.before); out.push(<ThoughtStep key={x.id} thought={x} />); }
    calls(items.length);
    return out;
  }, [items, thoughts, ended, kept, keep]);
  const bars: StepColour[] = [...thoughts.map((): StepColour => 'plain'), ...items.filter((i) => i !== now).map((i) => stepColour(i.action, i.line.status))];
  // Uncontrolled after the first draw: `open` is read once, and a flag keeps the group open from the moment it is set.
  const [start] = useState(open);
  const [flagged, setFlagged] = useState(opens);
  if (opens && !flagged) setFlagged(true);
  const total = sum.total + thoughts.length;
  const showRing = spinning && !opens && !now;
  return (
    <details open={start || flagged || opens ? true : undefined} className="@container/steps group/steps max-w-3xl" data-steps={sum.total} data-flag={flag}>
      <summary className="relative -mx-2 grid min-w-0 cursor-pointer list-none content-center gap-0.5 rounded-m px-2 py-0.5 text-[0.8125rem] text-muted transition-colors duration-150 hover:bg-surface-2 hover:text-ink group-open/steps:bg-surface-2 motion-reduce:transition-none pointer-coarse:min-h-11 [&::-webkit-details-marker]:hidden">
        <span className={`min-h-6 min-w-0 items-center gap-2.5 @max-[14rem]/steps:flex-wrap @max-[14rem]/steps:gap-y-0 ${text ? 'flex' : 'hidden group-open/steps:flex'}`}>
          <span aria-hidden className="flex min-w-0 shrink gap-0.5 overflow-hidden @max-[14rem]/steps:max-w-[20%]" data-strip>{bars.slice(-BARS).map((c, i) => <span key={i} className={`step-bar ${COLOUR[c]}`} />)}</span>
          {showRing && <Ring />}
          <span className="min-w-0 shrink-[999] truncate @max-[14rem]/steps:grow @max-[14rem]/steps:basis-[60%]"><span data-kinds>{text || (now && t(`activity-${now.action}-none`))}</span></span>
          {/* Never cut away with the words before it (t-18414): where room runs out those go first, then the bars; in a very
              narrow place, or with very large text, it has the next line. */}
          {failed > 0 && <span className="-ms-2.5 flex-none @max-[14rem]/steps:ms-0"><span className="@max-[14rem]/steps:sr-only">, </span><b className="font-semibold text-danger" data-failed-pill>{t('chat-steps-failed-pill', { count: failed })}</b></span>}
          {inside > 0 && <span className="flex-none text-xs group-open/steps:hidden @max-[22rem]/steps:sr-only" data-changes-inside>{t('chat-steps-changes-inside', { count: inside })}</span>}
          {flag && (flag !== 'call-failed' || failed === 0) && <span className={`flex flex-none items-center gap-1 text-xs font-medium ${flag === 'needs-you' ? 'text-needs-you' : 'text-danger'}`}><Icon name="warn" className="size-3" /><span className="@max-[22rem]/steps:sr-only">{flag === 'call-failed' ? t('chat-steps-call-failed', { count: 1 }) : t(flag === 'failed' ? 'chat-steps-failed' : 'chat-steps-needs-you')}</span></span>}
          <Icon name="chevron" className="size-3 flex-none transition-transform motion-reduce:transition-none rtl:rotate-180 group-open/steps:rotate-90!" />
          {sum.spanMs ? <span className="flex-none text-xs tabular-nums opacity-0 group-open/steps:opacity-100 group-hover/steps:opacity-100" data-span>{preciseDuration(sum.spanMs)}</span> : null}
        </span>
        {said && <span dir="ltr" className="truncate ps-3 font-mono text-xs group-open/steps:hidden" data-last-failed>{visible(said)}</span>}
        {now && <LiveStep item={now} />}
        {/* Start the accessible name with the visible words, then announce the count and spinner. */}
        <span className="sr-only">, {t('chat-steps-count', { count: total })}{showRing && `, ${t('chat-working')}`}</span>
      </summary>
      <ol className="m-0 grid list-none grid-cols-1 p-0 pt-0.5">
        {rows}
      </ol>
    </details>
  );
  // An entry that changed in place is a new object under the same id (ADR-0090): compare the lines themselves, not only how many, and an
  // edit's diff per line (audit F256): a diff updated in place draws again.
}, (a, b) => a.running === b.running && a.ended === b.ended && a.live === b.live && a.flag === b.flag && a.lines.length === b.lines.length && a.lines.every((l, i) => l === b.lines[i] && a.diffs?.get(l.id) === b.diffs?.get(l.id)) && (a.diffs?.size ?? 0) === (b.diffs?.size ?? 0)
  && (a.thoughts?.length ?? 0) === (b.thoughts?.length ?? 0) && (a.thoughts ?? NO_THOUGHTS).every((x, i) => { const y = b.thoughts?.[i]; return x === y || (x.id === y?.id && x.text === y.text && x.endMs === y.endMs && x.before === y.before); })
  && (a.cards?.length ?? 0) === (b.cards?.length ?? 0) && (a.cards ?? []).every((d, i) => d === b.cards?.[i]));

// A file the agent changed, in sight as a card: its name, how much changed and the way to it in Changes, then the lines numbered and
// coloured; a long change starts folded.
const DiffEntry = memo(function DiffEntry({ line, onReview }: { line: ChatLine; onReview?: () => void }) {
  useLanguage();
  const d = useMemo(() => parseHunks(line.text), [line.text]);
  const { dir, base } = pathParts(line.path);
  return (
    <div className="relative max-w-3xl overflow-hidden rounded-m bg-surface-1" data-diff-card>
      <details open={d.lines.length <= 24} className="group" data-diff-path={line.path}>
        <summary className={`flex min-h-9 pointer-coarse:min-h-11 min-w-0 cursor-pointer list-none items-center gap-2.5 py-1 ps-3.5 text-[0.8125rem] hover:bg-surface-2 [&::-webkit-details-marker]:hidden ${onReview ? 'pe-11 pointer-coarse:pe-13' : 'pe-3'}`} title={fullStamp(line.atMs)}>
          <span dir="ltr" className="min-w-0 truncate font-mono text-xs"><span className="text-muted">{visible(dir)}</span><span className="font-semibold text-ink">{visible(base)}</span></span>
          <Counts added={d.added} removed={d.removed} />
          <span className="flex-1" />
          <Icon name="chevron" className={CHEVRON} />
        </summary>
        <DiffLines lines={d.lines} fallback={line.text} />
      </details>
      {onReview && <button type="button" className="ide-iconbtn absolute end-1.5 top-1 pointer-coarse:top-0 pointer-coarse:size-11" onClick={onReview} aria-label={t('chat-open-changes')} title={t('chat-open-changes')} data-open-changes><Icon name="diff" /></button>}
    </div>
  );
});

// The files a turn, or the whole conversation, changed, as one quiet line: the count and totals, each file once (a press goes to its change
// in the conversation), and the way into the review screen when the window has one. `whole`: the line for the conversation, at its end.
const SHOWN_FILES = 6;
export const FilesChanged = memo(function FilesChanged({ lines, whole = false, onGo, onReview }: { lines: readonly ChatLine[]; whole?: boolean; onGo?: (path: string, from: Element) => void; onReview?: () => void }) {
  useLanguage();
  const files = useMemo(() => changedFiles(lines), [lines]);
  if (files.length === 0) return null;
  const added = files.reduce((n, f) => n + f.added, 0);
  const removed = files.reduce((n, f) => n + f.removed, 0);
  const base = (p: string) => pathParts(p).base;
  return (
    <div className="flex w-full flex-none flex-wrap items-center gap-x-2.5 gap-y-1 text-[0.8125rem] text-muted pointer-coarse:gap-y-5" data-files-changed={whole ? 'all' : ''}>
      <Icon name="diff" className="size-3.5 flex-none" />
      <span>{t(whole ? 'chat-files-all' : 'chat-files-title', { count: files.length })}</span>
      <Counts added={added} removed={removed} />
      <ul className="m-0 flex min-w-0 list-none flex-wrap gap-x-2.5 gap-y-1 p-0 pointer-coarse:gap-y-5">
        {files.slice(0, SHOWN_FILES).map((f) => <li key={f.path} className="min-w-0">
          <button type="button" dir="ltr" title={visible(f.path)} className="tap-target inline-flex h-6 max-w-full items-center font-mono text-xs text-muted hover:text-ink hover:underline" onClick={(e) => onGo?.(f.path, e.currentTarget)}>
            <span className="truncate">{visible(files.some((o) => o !== f && base(o.path) === base(f.path)) ? f.path : base(f.path))}</span>
          </button>
        </li>)}
        {files.length > SHOWN_FILES && <li className="self-center text-xs">{t('chat-files-more', { count: files.length - SHOWN_FILES })}</li>}
      </ul>
      {onReview && <button type="button" className="tap-target h-6 font-medium text-ink hover:underline" onClick={onReview}>{t('chat-review-changes')}</button>}
    </div>
  );
}, (a, b) => a.whole === b.whole && a.onGo === b.onGo && a.onReview === b.onReview && a.lines.length === b.lines.length && a.lines.every((l, i) => l === b.lines[i]));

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
  return (
    <button type="button" onClick={onGo} className="mx-auto flex h-7 w-full max-w-(--chat-column) min-w-0 items-center gap-2.5 rounded-s px-1 text-start text-xs text-muted transition-colors duration-150 hover:bg-surface-2 hover:text-ink pointer-coarse:min-h-11" data-plan-strip>
      <span aria-hidden className="flex w-20 flex-none gap-0.5" data-plan-bars>{planBars(strip.done, strip.total).map((s, i) => <span key={i} className={`h-0.75 flex-1 rounded-full ${s === 'done' ? 'bg-finished' : s === 'now' ? 'bg-working' : 'bg-line-strong'}`} />)}</span>
      {/* Its name is what it shows, after what it opens (t-16191). */}
      <span className="sr-only">{t('chat-plan-show')}: </span>
      <bdi className="min-w-0 truncate font-medium text-ink">{strip.step ? visible(strip.step) : t('chat-plan-label')}</bdi>
      <span className="sr-only">, </span>
      <span className="flex-none tabular-nums">{t('chat-plan-progress', { done: strip.done, total: strip.total })}</span>
      <Icon name="chevron" className="size-3 flex-none rtl:rotate-180" />
    </button>
  );
}

// An empty conversation (t-11614 F12): centred in the log, the agent's avatar, "Tell {name} what to do", and up to three of the commands
// the agent itself offers (never invented ones) as chips that put "/command " in the box and focus it; nothing is sent. With none, the
// title alone. `note` is the line an older node's agent keeps under it (it works through requests, not a terminal);
// `cards` are the project's open tasks to start from, over the commands (ChatStartCards.tsx, t-16175).
export function EmptyChat({ name, accent, kind, agentId, commands, onPick, note, cards }: { name: string; accent?: string; kind?: string; agentId?: string; commands: readonly CommandModel[]; onPick: (c: CommandModel) => void; note?: string; cards?: ReactNode }) {
  return (
    <div className="m-auto flex w-full max-w-md flex-col items-center gap-2 py-8 text-center" data-chat-empty>
      <AgentAvatar agentId={agentId} size="l" accent={accent ?? 'var(--agent-slate)'} kind={kind || name} />
      <p className="m-0 text-sm text-ink">{t('chat-empty-title', { name: visible(name) })}</p>
      {note && <p className="m-0 text-xs text-muted">{note}</p>}
      {cards}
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
/** The requests (by their machine's own id) this screen shows outside the conversation: their records leave what is asked to it. */
export const AskShownAbove = createContext<ReadonlySet<string> | undefined>(undefined);

// The pinned card or the shell announces the pending request. Keep its record browsable and still announce the outcome.
const PermissionRecord = memo(function PermissionRecord({ line, onShow }: { line: ChatLine; onShow?: () => void }) {
  useLanguage();
  const outcome = line.outcome ?? 'pending';
  // A record whose answer never came, or whose request is gone from the list, is the only place that still says what was asked.
  const above = useContext(AskShownAbove);
  const elsewhere = outcome === 'pending' && !!line.approvalId && !!above?.has(line.approvalId);
  return (
    <div role="note" aria-live={outcome === 'pending' && onShow ? 'off' : undefined} className={`flex max-w-3xl flex-wrap items-center gap-x-2.5 gap-y-1 rounded-m border border-transparent py-1.5 text-[0.8125rem] ${outcome === 'pending' ? 'bg-tint-needs px-3' : ''}`} data-permission={outcome} title={fullStamp(line.atMs)}>
      <span aria-hidden className={`grid size-5 flex-none place-items-center ${OUTCOME_TONE[outcome]}`}><Icon name={OUTCOME_ICON[outcome]} className="size-3.5" /></span>
      <span className="min-w-0 flex-1 break-words">
        {/* ADR-0101: an approval answered "always" says so (the agent remembers it). */}
        <span className="font-medium text-ink">{outcome === 'approved' && line.always ? t(alwaysText('permission-approved-always')) : t(`permission-${outcome}`)}</span>
        {line.text && !elsewhere && <> <code dir="ltr" className="rounded-xs border border-line bg-surface-2 px-1.5 py-0.5 font-mono text-xs text-muted">{visible(line.text)}</code></>}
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

export function Item({ item, running, ended, live, flag, open, diffs, lastReply, tookMs, notice, queued, onShowRequest, onReview }: { item: TranscriptItem; running?: boolean; ended?: boolean; live?: boolean; flag?: GroupFlag; open?: boolean; diffs?: ReadonlyMap<number, ChatLine>; lastReply?: boolean; tookMs?: number; notice: (l: ChatLine) => ReactNode; queued?: 'waiting' | 'not-sent'; onShowRequest?: () => void; onReview?: () => void }) {
  switch (item.kind) {
    case 'date': return <DateRule atMs={item.atMs} />;
    case 'user': return <UserText line={item.line} state={queued} />;
    case 'reply': return <Reply id={item.id} text={item.text} atMs={item.atMs} last={lastReply} tookMs={tookMs} />;
    case 'thought': return <ToolSteps lines={NO_LINES} thoughts={[{ ...item, before: 0 }]} running={running} />;
    case 'permission': return <PermissionRecord line={item.line} onShow={onShowRequest} />;
    case 'steps': {
      const cards = diffs?.size ? changesInSight(item.lines, diffs) : NO_LINES;
      // One shape with and without cards: the line, and every step the reader opened in it, stays the same element when a change arrives.
      return <div className="flex min-w-0 flex-col gap-1.5">
        <ToolSteps lines={item.lines} thoughts={item.thoughts} running={running} ended={ended} live={live} flag={flag} open={open} diffs={diffs} cards={cards} />
        {cards.map((d) => <DiffEntry key={d.id} line={d} onReview={onReview} />)}
      </div>;
    }
    case 'plan': return <PlanEntry line={item.line} latest={item.latest} />;
    case 'diff': return <DiffEntry line={item.line} onReview={onReview} />;
    case 'notice': return <>{notice(item.line)}</>;
  }
}
