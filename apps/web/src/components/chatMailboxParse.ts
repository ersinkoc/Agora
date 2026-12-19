// Pure, memoized parser for Team chat (mesh) messages: extracts subject/preview, Activity slot posts,
// collapsed base64/patch attachment cards, markdown blocks, and clickable commit/task/path/agent chips.
// Agent text is untrusted data: never parsed as HTML, control/bidi chars stripped via visible().
import { visible } from '../net/hidden';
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
const ACTIVITY_DONE_RE = /(?:^(?:\[[^\]]+\]\s*)?(?:(?:blackview|gmktec-ubuntu|mac|white)\/)?(?:agent-\d+[:\s]+)?done\b|\b(?:cargo (?:run )?done|gate on \w+(?: \w+)* ended|browser slot done|perf window (?:on \w+ )?(?:is clear|done))\b)/i;
const HOST_RE = /\b(blackview|gmktec-ubuntu|mac|white)\b/i;
const PART_HEADER_RE = /^---\s*PIECE\s+(.+?)\s+BEGIN(?:\s+\(([^)]+)\))?\s*---$/i;
const PART_END_RE = /^---\s*PIECE\s+.+?\s+END\s*---$/i;
const PART_LINE_RE = /^(?:part\s+\d+\/\d+|sha256[:=]\s*[0-9a-f]{8,64})\b/i;
const BASE64_LINE_RE = /^[A-Za-z0-9+/=]{48,}$/;

const INLINE_RE = /(`[^`\n]+`|\*\*[^*\n]+\*\*|\bt-\d{1,20}\b|\b(?:blackview|gmktec-ubuntu|mac|white)\/agent-\d+\b|\bagent-\d+\b|(?:apps|crates|docs|scripts|locales|schema|manifests|bench|packages)\/[A-Za-z0-9._/-]+|\b[0-9a-f]{7,40}\b)/g;

export function tokenizeInline(text: string): InlineToken[] {
  const out: InlineToken[] = [];
  let last = 0;
  for (const m of text.matchAll(INLINE_RE)) {
    const idx = m.index ?? 0;
    if (idx > last) out.push({ kind: 'text', text: text.slice(last, idx) });
    const tok = m[0];
    if (tok.startsWith('`') && tok.endsWith('`') && tok.length >= 2) {
      out.push({ kind: 'code', text: tok.slice(1, -1) });
    } else if (tok.startsWith('**') && tok.endsWith('**') && tok.length >= 4) {
      out.push({ kind: 'bold', tokens: tokenizeInline(tok.slice(2, -2)) });
    } else if (/^t-\d{1,20}$/.test(tok)) {
      // t-10952: a task chip only where the number stands as a word (never `t-12.md` or `src/t-12`), as the window's other readers.
      if (!standsAsWord(text, idx, idx + tok.length)) out.push({ kind: 'text', text: tok });
      else out.push({ kind: 'chip', chip: 'task', text: tok, value: tok });
    } else if (/^(?:(?:blackview|gmktec-ubuntu|mac|white)\/)?agent-\d+$/.test(tok)) {
      out.push({ kind: 'chip', chip: 'agent', text: tok, value: tok });
    } else if (tok.includes('/')) {
      const cleanPath = tok.replace(/[.,;:!?)]+$/, '');
      const trail = tok.slice(cleanPath.length);
      out.push({ kind: 'chip', chip: 'path', text: cleanPath, value: cleanPath });
      if (trail) out.push({ kind: 'text', text: trail });
    } else if (/^[0-9a-f]{7,40}$/.test(tok) && /[a-f]/.test(tok) && /\d/.test(tok)) {
      out.push({ kind: 'chip', chip: 'hash', text: tok.slice(0, 9), value: tok });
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
      attachments.push({ name, part: meta, bytes, sha, raw: rawLines.join('\n') });
      continue;
    }
    if (BASE64_LINE_RE.test(line.trim())) {
      const rawLines = [line];
      let bytes = line.trim().length;
      i++;
      while (i < lines.length && (BASE64_LINE_RE.test((lines[i] ?? '').trim()) || PART_LINE_RE.test((lines[i] ?? '').trim()))) {
        const cur = lines[i] ?? '';
        rawLines.push(cur);
        bytes += cur.trim().length;
        i++;
      }
      attachments.push({ name: 'patch.b64', bytes, raw: rawLines.join('\n') });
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
    if (line.trimStart().startsWith('```')) {
      const lang = line.trimStart().slice(3).trim() || undefined;
      const code: string[] = [];
      i++;
      while (i < lines.length && !(lines[i] ?? '').trimStart().startsWith('```')) {
        code.push(lines[i] ?? '');
        i++;
      }
      if (i < lines.length) i++;
      blocks.push({ kind: 'code', lang, text: code.join('\n') });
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
      if (!cur.trim() || cur.trimStart().startsWith('```') || /^\s*[-*•]\s+/.test(cur)) break;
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

  const cleanBody = visible(m.body).replace(/\r\n/g, '\n');
  const chMatch = CHANNEL_PREFIX.exec(cleanBody);
  const channel = chMatch?.[1] ?? (m.to.startsWith('#') ? visible(m.to) : undefined);
  const bodyNoChan = chMatch ? cleanBody.slice(chMatch[0].length) : cleanBody;
  const rawLines = bodyNoChan.split('\n');
  const { kept, attachments } = extractAttachments(rawLines);
  const allBlocks = parseBlocks(kept);

  const nonEmpty = kept.map((l) => l.trim()).filter(Boolean);
  const firstClean = (nonEmpty[0] ?? (attachments[0] ? `[${attachments[0].name}]` : '')).replace(/\*\*/g, '');
  let rawSubject = firstClean;
  if (rawSubject.length > 96) {
    const sent = /^.{12,96}?[.!?](?=\s|$)/.exec(rawSubject);
    rawSubject = sent ? sent[0] : `${safeSlice(rawSubject, 95)}…`;
  }
  const subject = rawSubject;
  const firstIdx = kept.findIndex((l) => l.trim().length > 0);
  const bodyLines = firstIdx >= 0 && firstClean === subject && (nonEmpty.length > 1 || attachments.length > 0)
    ? [...kept.slice(0, firstIdx), ...kept.slice(firstIdx + 1)]
    : kept;
  const blocks = parseBlocks(bodyLines);
  // A first line cut to its first sentence keeps the rest for the preview.
  const cut = subject === firstClean ? '' : firstClean.slice(subject.endsWith('…') ? subject.length - 1 : subject.length).trim();
  const restPreview = [cut, ...nonEmpty.slice(1)].filter(Boolean).join(' ').replace(/\*\*/g, '');
  const preview = restPreview.length > 120 ? `${safeSlice(restPreview, 119)}…` : restPreview;

  const trimmed = bodyNoChan.trim();
  const explicitDone = ACTIVITY_DONE_RE.test(trimmed) || /^done[.!]?$/i.test(trimmed);
  const willPostDone = /I'll post ["']done["']/i.test(trimmed);
  const isStart = willPostDone || (!explicitDone && ACTIVITY_START_RE.test(trimmed));
  const isDone = !isStart && explicitDone;
  const isActivity = (isStart || isDone) && trimmed.length < 480;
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
    searchText: `${visible(m.from)} ${visible(m.to)} ${visible(m.toMachine ?? '')} ${[...tasks, ...hashes, ...paths].join(' ')} ${cleanBody}`.toLowerCase(),
  };
  CACHE.set(m, parsed);
  return parsed;
}

const EXACT_TASK_RE = /^t-\d{3,6}$/;
const EXACT_HASH_RE = /^[0-9a-f]{7,40}$/;

/** Matches space-separated search terms; task ids (`t-5967`) and commit hashes match extracted tokens cleanly. */
export function matchesMailboxSearch(p: ParsedMailboxMessage, query: string): boolean {
  const trimmed = query.trim().toLowerCase();
  if (!trimmed) return true;
  for (const term of trimmed.split(/\s+/)) {
    if (EXACT_TASK_RE.test(term)) {
      if (!p.tasks.some((id) => id.toLowerCase() === term)) return false;
    } else if (EXACT_HASH_RE.test(term) && /[a-f]/.test(term) && /\d/.test(term)) {
      if (!p.hashes.some((h) => h.toLowerCase().startsWith(term))) return false;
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
