// Pure, memoized parser for Team chat (mesh) messages: extracts subject/preview, Activity slot posts,
// collapsed base64/patch attachment cards, markdown blocks, and clickable commit/task/path/agent chips.
// Agent text is untrusted data: never parsed as HTML, control/bidi chars stripped via visible().
import { searchFold } from '../searchFold';
import { visible } from '../net/hidden';
import { visibleText } from '../net/untrustedText';
import { standsAsWord } from './TaskRef';
import type { MessageModel } from '../net/view';

export type ChipKind = 'hash' | 'task' | 'path' | 'agent';

export type InlineToken =
  | { kind: 'text'; text: string }
  | { kind: 'bold'; tokens: InlineToken[] }
  | { kind: 'code'; text: string }
  | { kind: 'chip'; chip: ChipKind; text: string; value: string };

export type BodyBlock =
  | { kind: 'paragraph'; tokens: InlineToken[] }
  | { kind: 'list'; items: InlineToken[][] }
  | { kind: 'code'; lang?: string; text: string };

export interface PatchAttachment {
  name: string;
  part?: string;
  bytes: number;
  sha?: string;
  raw: string;
}

export interface GroupedAttachment {
  name: string;
  partCount: number;
  partTotal?: number;
  bytes: number;
  sha?: string;
  raw: string;
}

export interface ParsedMailboxMessage {
  subject: string;
  preview: string;
  channel?: string;
  isActivity: boolean;
  activityKind?: 'start' | 'done';
  activityHost?: string;
  needsReply: boolean;
  attachments: PatchAttachment[];
  blocks: BodyBlock[];
  hashes: string[];
  tasks: string[];
  paths: string[];
  searchText: string;
}

const CACHE = new WeakMap<MessageModel, ParsedMailboxMessage>();

const CHANNEL_PREFIX = /^\[(#[^\]]+)\]\s*/;
const ACTIVITY_START_RE = /(?:\b(?:starting a cargo run|one cargo run on|a cargo run on|cargo run on|perf window on|browser slot on)\b|I'll post ["']done["'])/i;
const ACTIVITY_DONE_RE = /(?:^(?:\[[^\]]+\]\s*)?(?:(?:blackview|gmktec-ubuntu|mac|white)\/)?(?:agent-\d+[:\s]+)?done(?:[.!]?\s*$|[.,]?\s+(?:a )?(?:cargo run|perf window|browser slot)\b)|\b(?:cargo (?:run )?done|gate on \w+(?: \w+)* ended|browser slot done|perf window (?:on \w+ )?(?:is clear|done))\b)/i;
/** Activity is hidden until it is asked for, so only a short announcement is one: a longer text, or a "done" with a result after it ("DONE
 *  t-12: 3 of 9 tests are red"), says more than that a run began or ended (F518764). */
const ACTIVITY_MAX = 160;
/** What an announcement never holds: a question, a word for something red other than "0 failed", or, in any language, a count after its
 *  "done" that is not of passed tests or of time. */
const NOT_ACTIVITY = /\?|(?<!\b(?:0|no|without) )\b(?:fail(?:s|ed|ure|ures|ing)?|red|errors?|broken|blocked|crash(?:es|ed)?|must)\b/i;
const COUNT_AFTER_DONE = /\bdone\b.*?(?<![\d:./])(?!0\s)\d+\s+(?!(?:tests?\s+)?(?:passed|ok|green)\b|(?:s|sec|seconds?|min|minutes?|h|hours?)\b)\p{L}/isu;
const HOST_RE = /\b(blackview|gmktec-ubuntu|mac|white)\b/i;
const PART_HEADER_RE = /^---\s*PIECE\s+(.+?)\s+BEGIN(?:\s+\(([^)]+)\))?\s*---$/i;
const PART_END_RE = /^---\s*PIECE\s+.+?\s+END\s*---$/i;
const PART_LINE_RE = /^(?:part\s+\d+\/\d+|sha256[:=]\s*[0-9a-f]{8,64})\b/i;
const BASE64_LINE_RE = /^[A-Za-z0-9+/=]{48,}$/;
/** A line of base64 that begins a collapsed card. A checksum alone on its line or a rule of `=` is the message's own text (F518762). */
const startsBase64 = (line: string) => BASE64_LINE_RE.test(line) && /[A-Z]/.test(line) && /[a-z]/.test(line);
/** Bold as people write it: the stars touch the words. The stars of `src/**\/a.ts` and of `2 ** 3 ** 4` are text (F518762). */
const BOLD = String.raw`(?<![\w/*.])\*\*(?=[^\s*])[^*\n]*?(?<=[^\s*])\*\*(?![\w/*])`;
const BOLD_RE = new RegExp(BOLD, 'g');
const withoutBold = (s: string) => s.replace(BOLD_RE, (x) => x.slice(2, -2));
/** An opening fence has no backtick after it: "```npm test```" on one line is a sentence. */
const isFence = (line: string) => /^\s*```[^`]*$/.test(line);

// A commit's number stands as a word: not a part of a UUID, a longer name or a file name (F518762).
const INLINE_RE = new RegExp(String.raw`(\`[^\`\n]+\`|${BOLD}|\bt-\d{1,20}\b|(?<![\w./-])(?:[\w.-]+\/)?agent-\d+\b(?![\w/-])|(?<![\w./-])(?:apps|crates|docs|scripts|locales|schema|manifests|bench|packages)\/[A-Za-z0-9._/-]+|(?<![\w-])[0-9a-f]{7,40}(?![\w-]|\.\w))`, 'g');

export function tokenizeInline(text: string): InlineToken[] {
  const out: InlineToken[] = [];
  let last = 0;
  for (const m of text.matchAll(INLINE_RE)) {
    const idx = m.index ?? 0;
    if (idx > last) out.push({ kind: 'text', text: text.slice(last, idx) });
    const tok = m[0];
    if (tok.startsWith('`') && tok.endsWith('`') && tok.length >= 2) {
      out.push({ kind: 'code', text: visible(tok.slice(1, -1)) });
    } else if (tok.startsWith('**') && tok.endsWith('**') && tok.length >= 4) {
      out.push({ kind: 'bold', tokens: tokenizeInline(tok.slice(2, -2)) });
    } else if (/^t-\d{1,20}$/.test(tok)) {
      // t-10952: a task chip only where the number stands as a word (never `t-12.md` or `src/t-12`), as the window's other readers.
      if (!standsAsWord(text, idx, idx + tok.length)) out.push({ kind: 'text', text: tok });
      else out.push({ kind: 'chip', chip: 'task', text: tok, value: tok });
    } else if (/^(?:[\w.-]+\/)?agent-\d+$/.test(tok)) {
      out.push({ kind: 'chip', chip: 'agent', text: tok, value: tok });
    } else if (tok.includes('/')) {
      const cleanPath = tok.replace(/[.,;:!?)]+$/, '');
      const trail = tok.slice(cleanPath.length);
      out.push({ kind: 'chip', chip: 'path', text: cleanPath, value: cleanPath });
      if (trail) out.push({ kind: 'text', text: trail });
    } else if (/^[0-9a-f]{7,40}$/.test(tok) && /[a-f]/.test(tok) && /\d/.test(tok)) {
      out.push({ kind: 'chip', chip: 'hash', text: tok, value: tok });
    } else {
      out.push({ kind: 'text', text: tok });
    }
    last = idx + tok.length;
  }
  if (last < text.length) out.push({ kind: 'text', text: text.slice(last) });
  return out;
}

function extractAttachments(lines: string[]): { kept: string[]; attachments: PatchAttachment[] } {
  const kept: string[] = [];
  const attachments: PatchAttachment[] = [];
  let i = 0;
  while (i < lines.length) {
    const line = lines[i] ?? '';
    const begin = PART_HEADER_RE.exec(line.trim());
    if (begin) {
      const name = begin[1]?.trim() || 'patch.part';
      const meta = begin[2]?.trim();
      const rawLines = [line];
      let bytes = 0;
      let sha: string | undefined;
      i++;
      while (i < lines.length) {
        const cur = lines[i] ?? '';
        rawLines.push(cur);
        const shaMatch = /sha256[:=]\s*([0-9a-f]{8,64})/i.exec(cur);
        if (shaMatch?.[1]) sha = shaMatch[1].slice(0, 12);
        if (PART_END_RE.test(cur.trim())) { i++; break; }
        bytes += cur.length;
        i++;
      }
      attachments.push({ name, part: meta, bytes, sha, raw: visible(rawLines.join('\n')) });
      continue;
    }
    if (startsBase64(line.trim())) {
      const rawLines = [line];
      let bytes = line.trim().length;
      i++;
      while (i < lines.length && (BASE64_LINE_RE.test((lines[i] ?? '').trim()) || PART_LINE_RE.test((lines[i] ?? '').trim()))) {
        const cur = lines[i] ?? '';
        rawLines.push(cur);
        bytes += cur.trim().length;
        i++;
      }
      attachments.push({ name: 'patch.b64', bytes, raw: visible(rawLines.join('\n')) });
      continue;
    }
    kept.push(line);
    i++;
  }
  return { kept, attachments };
}

function parseBlocks(lines: string[]): BodyBlock[] {
  const blocks: BodyBlock[] = [];
  let i = 0;
  while (i < lines.length) {
    const line = lines[i] ?? '';
    if (!line.trim()) { i++; continue; }
    if (isFence(line)) {
      const lang = line.trimStart().slice(3).trim() || undefined;
      const code: string[] = [];
      i++;
      while (i < lines.length && !(lines[i] ?? '').trimStart().startsWith('```')) {
        code.push(lines[i] ?? '');
        i++;
      }
      if (i < lines.length) i++;
      blocks.push({ kind: 'code', lang, text: visible(code.join('\n')) });
      continue;
    }
    if (/^\s*[-*•]\s+/.test(line)) {
      const items: InlineToken[][] = [];
      while (i < lines.length && /^\s*[-*•]\s+/.test(lines[i] ?? '')) {
        items.push(tokenizeInline((lines[i] ?? '').replace(/^\s*[-*•]\s+/, '')));
        i++;
      }
      blocks.push({ kind: 'list', items });
      continue;
    }
    const para: string[] = [];
    while (i < lines.length) {
      const cur = lines[i] ?? '';
      if (!cur.trim() || isFence(cur) || /^\s*[-*•]\s+/.test(cur)) break;
      para.push(cur);
      i++;
    }
    blocks.push({ kind: 'paragraph', tokens: tokenizeInline(para.join('\n')) });
  }
  return blocks;
}

/** A list row's second line: what the message says beyond its subject, or none when the subject is all of it (t-6063, agent-224's
 * review: a one-sentence message read twice). */
function safeSlice(s: string, max: number): string {
  if (s.length <= max) return s;
  const code = s.charCodeAt(max - 1);
  return code >= 0xd800 && code <= 0xdbff ? s.slice(0, max - 1) : s.slice(0, max);
}

export function previewLine(p: Pick<ParsedMailboxMessage, 'subject' | 'preview'>): string | undefined {
  const more = p.preview.trim();
  return more && more !== p.subject.trim() ? more : undefined;
}

export function parseMailboxMessage(m: MessageModel): ParsedMailboxMessage {
  const cached = CACHE.get(m);
  if (cached) return cached;

  const cleanBody = visibleText(m.body);
  const chMatch = CHANNEL_PREFIX.exec(cleanBody);
  const channel = chMatch?.[1] ?? (m.to.startsWith('#') ? visible(m.to) : undefined);
  const bodyNoChan = chMatch ? cleanBody.slice(chMatch[0].length) : cleanBody;
  const rawLines = bodyNoChan.split('\n');
  const { kept, attachments } = extractAttachments(rawLines);
  const allBlocks = parseBlocks(kept);

  const nonEmpty = kept.map((l) => l.trim()).filter(Boolean);
  // A message that begins with a code block: its first line of code names it, and the block stays whole.
  const fenced = isFence(nonEmpty[0] ?? '');
  const firstClean = withoutBold((fenced ? nonEmpty[1] ?? nonEmpty[0] : nonEmpty[0]) ?? (attachments[0] ? `[${attachments[0].name}]` : ''));
  let rawSubject = firstClean;
  if (rawSubject.length > 96) {
    const sent = /^.{12,96}?[.!?](?=\s|$)/.exec(rawSubject);
    // Cut between two words, so the preview does not begin inside one (F518765); a single long word is cut where it stands.
    const head = safeSlice(rawSubject, 95);
    const space = head.search(/\s\S*$/);
    rawSubject = sent ? sent[0] : `${space > 40 ? head.slice(0, space) : head}…`;
  }
  const subject = rawSubject;
  const firstIdx = kept.findIndex((l) => l.trim().length > 0);
  const bodyLines = firstIdx >= 0 && !fenced && firstClean === subject && (nonEmpty.length > 1 || attachments.length > 0)
    ? [...kept.slice(0, firstIdx), ...kept.slice(firstIdx + 1)]
    : kept;
  const blocks = parseBlocks(bodyLines);
  // A first line cut to its first sentence keeps the rest for the preview.
  const cut = subject === firstClean ? '' : firstClean.slice(subject.endsWith('…') ? subject.length - 1 : subject.length).trim();
  const restPreview = [cut, ...nonEmpty.slice(fenced ? 2 : 1)].filter(Boolean).map(withoutBold).join(' ');
  const preview = restPreview.length > 120 ? `${safeSlice(restPreview, 119)}…` : restPreview;

  const trimmed = bodyNoChan.trim();
  const explicitDone = ACTIVITY_DONE_RE.test(trimmed) || /^done[.!]?$/i.test(trimmed);
  const willPostDone = /I'll post ["']done["']/i.test(trimmed);
  const isStart = willPostDone || (!explicitDone && ACTIVITY_START_RE.test(trimmed));
  const isDone = !isStart && explicitDone;
  const isActivity = (isStart || isDone) && trimmed.length <= ACTIVITY_MAX && !NOT_ACTIVITY.test(trimmed) && !COUNT_AFTER_DONE.test(trimmed);
  const activityKind = isStart ? 'start' : isDone ? 'done' : undefined;
  const hostMatch = HOST_RE.exec(trimmed);
  const activityHost = hostMatch?.[1]?.toLowerCase();

  const needsReply = !m.person && /\?|OK to push|waiting on your OK/i.test(trimmed) && !isActivity;

  const hashes = new Set<string>();
  const tasks = new Set<string>();
  const paths = new Set<string>();
  for (const b of allBlocks) {
    const tokenLists = b.kind === 'paragraph' ? [b.tokens] : b.kind === 'list' ? b.items : [];
    const visit = (toks: readonly InlineToken[]) => {
      for (const tok of toks) {
        if (tok.kind === 'bold') visit(tok.tokens);
        else if (tok.kind === 'chip') {
          if (tok.chip === 'hash') hashes.add(tok.value);
          else if (tok.chip === 'task') tasks.add(tok.value);
          else if (tok.chip === 'path') paths.add(tok.value);
        }
      }
    };
    for (const toks of tokenLists) visit(toks);
  }

  const parsed: ParsedMailboxMessage = {
    subject,
    preview,
    channel,
    isActivity,
    activityKind,
    activityHost,
    needsReply,
    attachments,
    blocks,
    hashes: [...hashes],
    tasks: [...tasks],
    paths: [...paths],
    searchText: searchFold(`${visible(m.from)} ${visible(m.to)} ${visible(m.toMachine ?? '')} ${[...tasks, ...hashes, ...paths].join(' ')} ${cleanBody}`),
  };
  CACHE.set(m, parsed);
  return parsed;
}

const EXACT_TASK_RE = /^t-\d{3,6}$/;
const EXACT_HASH_RE = /^[0-9a-f]{7,40}$/;

/** Whether `term` stands in the text as a word, or with `start` as the start of one: a number in a code block or between backticks has no chip. */
function standsIn(text: string, term: string, start = false): boolean {
  return new RegExp(`(?<![\\w-])${term}${start ? '' : '(?![\\w-])'}`).test(text);
}

/** Matches space-separated search terms; task ids (`t-5967`) and commit hashes match extracted tokens cleanly. */
export function matchesMailboxSearch(p: ParsedMailboxMessage, query: string): boolean {
  const trimmed = searchFold(query.trim());
  if (!trimmed) return true;
  for (const term of trimmed.split(/\s+/)) {
    if (EXACT_TASK_RE.test(term)) {
      if (!p.tasks.some((id) => id.toLowerCase() === term) && !standsIn(p.searchText, term)) return false;
    } else if (EXACT_HASH_RE.test(term) && /[a-f]/.test(term) && /\d/.test(term)) {
      if (!p.hashes.some((h) => h.toLowerCase().startsWith(term)) && !standsIn(p.searchText, term, true)) return false;
    } else if (!p.searchText.includes(term)) {
      return false;
    }
  }
  return true;
}

export interface FoldedActivityItem {
  m: MessageModel;
  p: ParsedMailboxMessage;
  durationMs?: number;
}

/** Folds matching Activity start/done pairs (newest first) from the same sender/host into one row with duration. */
export function foldActivityPairs(items: readonly MessageModel[]): FoldedActivityItem[] {
  const starts = new Map<string, MessageModel>();
  const skip = new Set<MessageModel>();
  const durations = new Map<MessageModel, number>();
  // Walk oldest -> newest so each `start` pairs with the next `done` from the same sender+host.
  const chronological = [...items].sort((a, b) => a.atMs - b.atMs);
  for (const m of chronological) {
    const p = parseMailboxMessage(m);
    if (!p.isActivity) continue;
    const key = `${m.fromId ?? m.from}:${p.activityHost ?? ''}`;
    if (p.activityKind === 'start') {
      starts.set(key, m);
    } else if (p.activityKind === 'done') {
      const st = starts.get(key);
      if (st && m.atMs >= st.atMs) {
        durations.set(m, m.atMs - st.atMs);
        skip.add(st);
        starts.delete(key);
      }
    }
  }
  const out: FoldedActivityItem[] = [];
  for (const m of items) {
    if (skip.has(m)) continue;
    out.push({ m, p: parseMailboxMessage(m), durationMs: durations.get(m) });
  }
  return out;
}

const PART_NUM_RE = /^part\s+(\d+)\s*\/\s*(\d+)$/i;

/** Groups multi-part PIECE attachments (`part i/N`) for the same file across messages into one summary card. */
export function groupPatchParts(attachments: readonly PatchAttachment[], allMessages: readonly MessageModel[]): GroupedAttachment[] {
  const seenNames = new Set<string>();
  const out: GroupedAttachment[] = [];
  for (const att of attachments) {
    const pm = att.part ? PART_NUM_RE.exec(att.part.trim()) : null;
    if (!pm) {
      out.push({ name: att.name, partCount: 1, bytes: att.bytes, sha: att.sha, raw: att.raw });
      continue;
    }
    if (seenNames.has(att.name)) continue;
    seenNames.add(att.name);
    const total = Number(pm[2]);
    const parts = new Map<number, PatchAttachment>();
    for (const msg of allMessages) {
      for (const candidate of parseMailboxMessage(msg).attachments) {
        if (candidate.name !== att.name || !candidate.part) continue;
        const cm = PART_NUM_RE.exec(candidate.part.trim());
        if (cm && Number(cm[2]) === total) parts.set(Number(cm[1]), candidate);
      }
    }
    if (parts.size === 0) parts.set(Number(pm[1]), att);
    const sorted = [...parts.entries()].sort((a, b) => a[0] - b[0]).map((x) => x[1]);
    out.push({
      name: att.name,
      partCount: sorted.length,
      partTotal: total,
      bytes: sorted.reduce((acc, x) => acc + x.bytes, 0),
      sha: sorted[0]?.sha ?? att.sha,
      raw: sorted.map((x) => x.raw).join('\n\n'),
    });
  }
  return out;
}
