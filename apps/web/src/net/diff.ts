// Reads the unified diff a node returns (`git.diff`) into files, hunks and numbered lines the review screen can show, and derives
// what that screen needs from them: rows side by side, files by folder, the unchanged lines between hunks, the changed part of a
// changed line. Pure: text in, data out.

export type DiffStatus = 'added' | 'deleted' | 'modified' | 'renamed';

export interface DiffLine {
  kind: 'add' | 'del' | 'ctx' | 'hunk';
  text: string;
  /** Line number in the old file (deleted and unchanged lines). */
  oldNo?: number;
  /** Line number in the new file (added and unchanged lines). */
  newNo?: number;
  /** git's "\ No newline at end of file" followed this line. */
  noEol?: boolean;
  /** The line ended in CR LF in its file (the CR is not part of `text`). */
  cr?: boolean;
}

export interface DiffHunk {
  oldStart: number;
  oldLines: number;
  newStart: number;
  newLines: number;
  /** The text git shows after the second `@@` (often the enclosing function). */
  section: string;
  /** Index of this hunk's `hunk` line in the file's `lines`. */
  at: number;
}

export interface DiffFile {
  path: string;
  /** The name before a rename. */
  oldPath?: string;
  status: DiffStatus;
  binary: boolean;
  added: number;
  removed: number;
  lines: DiffLine[];
  hunks: DiffHunk[];
  /** The diff was cut off inside this file (the node answers at most `MAX_DIFF_BYTES`). */
  partial?: boolean;
  /** ADR-0080: the node treats this file as secret by its name and sent no content; `added` and `removed` are its counts. */
  secret?: boolean;
  /** These counts describe the whole file even if its diff text is partial or absent. */
  numstat?: boolean;
  /** ADR-0071: the diff text did not reach this file. */
  unread?: boolean;
  /** Not a plain text file on both sides (a link, a submodule, or a file that became one): its lines are the link's target or the
   *  submodule's commit, so there is no rest of the file to show around them. */
  special?: boolean;
  /** A copy of another file (its status is `added`): with no lines it is the same text, not an empty file. */
  copy?: boolean;
}

/** A changed secret file as `git.diff` reports it (`GitDiffResult.secret_files`): counts only, no value. */
export interface SecretChange { path: string; added: number; removed: number }

/** A changed file as `git.diff` names it (`GitDiffResult.paths`, ADR-0071), whether or not the diff text reached it. */
export interface ChangedName { path: string; oldPath?: string; status: DiffStatus; binary: boolean; added?: number; removed?: number }

/** A diff as the views take it: the text, or the text with what the node says beside it: the secret files it left out of the text,
 *  every changed file by name (`paths`, at most 5,000: `pathsCut` when there were more) and whether it cut the text (`cut`). */
export type DiffSource = string | {
  diff: string;
  secretFiles?: readonly SecretChange[];
  paths?: readonly ChangedName[];
  pathsCut?: boolean;
  cut?: boolean;
};

export const diffText = (src: DiffSource): string => (typeof src === 'string' ? src : src.diff);

/** `GitDiffResult` as protobufjs decodes it: the fields `diffSource` reads. */
export interface GitDiffFields {
  diff?: string | null;
  secretFiles?: readonly { path?: string | null; added?: number | null; removed?: number | null }[] | null;
  paths?: readonly { path?: Uint8Array | null; status?: number | null; oldPath?: Uint8Array | null; binary?: boolean | null; added?: number | null; removed?: number | null }[] | null;
  pathsTruncated?: boolean | null;
  diffTruncated?: boolean | null;
}

// `ChangedPathStatus` by number (schema/agora/v1/commands.proto): a copy is a new file here, a type change a change of the file.
const STATUS_OF: Record<number, DiffStatus> = { 1: 'added', 2: 'modified', 3: 'deleted', 4: 'renamed', 5: 'added', 6: 'modified' };

// A name is bytes on the machine (ADR-0071 item 4): shown as UTF-8, a byte that is not becoming U+FFFD as in git's quoted names.
const nameOf = (b: Uint8Array | null | undefined): string => (b && b.length > 0 ? new TextDecoder('utf-8', { ignoreBOM: true }).decode(b) : '');

/** What the views take from a `git.diff` answer. A node from before ADR-0071 sends neither names nor the cut flag (both read as
 *  empty), so the answer stays the text and the cut is judged by its length. */
export function diffSource(r: GitDiffFields | null | undefined): DiffSource {
  const diff = r?.diff ?? '';
  const secretFiles = (r?.secretFiles ?? []).map((c) => ({ path: c.path ?? '', added: Number(c.added ?? 0), removed: Number(c.removed ?? 0) }));
  const paths: ChangedName[] = (r?.paths ?? []).map((p) => {
    const oldPath = nameOf(p.oldPath);
    return { path: nameOf(p.path), ...(oldPath ? { oldPath } : {}), status: STATUS_OF[p.status ?? 0] ?? 'modified', binary: !!p.binary,
      ...(p.added != null && p.removed != null && !p.binary ? { added: p.added, removed: p.removed } : {}) };
  }).filter((p) => p.path !== '');
  const named = paths.length > 0 || !!r?.diffTruncated;
  if (!named && secretFiles.length === 0) return diff;
  return {
    diff,
    ...(secretFiles.length > 0 ? { secretFiles } : {}),
    ...(named ? { cut: !!r?.diffTruncated } : {}),
    ...(paths.length > 0 ? { paths, pathsCut: !!r?.pathsTruncated } : {}),
  };
}

/** Was the diff text cut? As the node says (ADR-0071), or, from an older node, as its length says. */
export const diffCut = (src: DiffSource): boolean => (typeof src !== 'string' && src.cut !== undefined ? src.cut : isTruncated(diffText(src)));

/** Does the node name every changed file (ADR-0071), so files the text does not reach are listed as unread? */
export const namesAll = (src: DiffSource): boolean => typeof src !== 'string' && src.paths !== undefined && !src.pathsCut;

/** The files of a diff: a secret one marked and carrying the node's counts (its section has no hunk), then each file the node names
 *  that the text does not reach, marked unread. */
export function readDiff(src: DiffSource): DiffFile[] {
  const files = parseDiff(diffText(src), diffCut(src));
  if (typeof src === 'string') return files;
  const secret = src.secretFiles ?? [];
  const by = new Map(secret.map((c) => [c.path, c]));
  const byPath = new Map(files.map((file) => [file.path, file]));
  for (const n of src.paths ?? []) {
    let file = byPath.get(n.path);
    if (!file) {
      file = { path: n.path, ...(n.oldPath ? { oldPath: n.oldPath } : {}), status: n.status, binary: n.binary, added: 0, removed: 0, lines: [], hunks: [], unread: true };
      byPath.set(n.path, file);
      files.push(file);
    }
    file.binary ||= n.binary;
    if (!file.binary && n.added !== undefined && n.removed !== undefined) {
      file.added = n.added;
      file.removed = n.removed;
      file.numstat = true;
    }
  }
  if (secret.length === 0) return files;
  for (const f of files) {
    const c = by.get(f.path);
    if (c) { f.secret = true; f.added = c.added; f.removed = c.removed; f.binary = false; f.lines = []; f.hunks = []; delete f.unread; }
  }
  return files;
}

export function hasLineCounts(file: DiffFile): boolean {
  return !file.binary && (!!file.secret || !!file.numstat || (!file.unread && !file.partial));
}

export function lineTotals(files: readonly DiffFile[], missingFiles = false) {
  let added = 0, removed = 0, counted = 0, incomplete = missingFiles;
  for (const file of files) {
    if (hasLineCounts(file)) {
      added += file.added;
      removed += file.removed;
      counted++;
    } else if (!file.binary) {
      incomplete = true;
    }
  }
  return { added, removed, counted, incomplete };
}

/** The most a node answers for one diff (`MAX_DIFF_BYTES` in agora-node's control.rs); it cuts at a character boundary. */
export const MAX_DIFF_BYTES = 512 * 1024;

/** Was this diff cut off by the node? It cuts to at most `MAX_DIFF_BYTES`, never more than 3 bytes short of it. */
export function isTruncated(text: string): boolean {
  return text.length * 3 >= MAX_DIFF_BYTES - 3 && new TextEncoder().encode(text).length >= MAX_DIFF_BYTES - 3;
}

const ESCAPES: Record<string, number> = { a: 7, b: 8, t: 9, n: 10, v: 11, f: 12, r: 13, '"': 34, '\\': 92 };

/** A path as git prints it: plain, or C-quoted (`"a/caf\303\251"`) when it holds unusual bytes. */
export function unquote(s: string): string {
  if (s.length < 2 || !s.startsWith('"') || !s.endsWith('"')) return s;
  const bytes: number[] = [];
  const body = s.slice(1, -1);
  const utf8 = new TextEncoder();
  for (let i = 0; i < body.length; i++) {
    // One code point at a time: a character outside the BMP is two UTF-16 units, and each alone would encode as U+FFFD.
    const c = String.fromCodePoint(body.codePointAt(i) ?? 0);
    if (c !== '\\') {
      for (const b of utf8.encode(c)) bytes.push(b);
      i += c.length - 1;
      continue;
    }
    const n = body[i + 1] ?? '';
    if (/[0-7]/.test(n)) {
      bytes.push(parseInt(body.slice(i + 1, i + 4), 8) & 0xff);
      i += 3;
    } else {
      bytes.push(ESCAPES[n] ?? n.charCodeAt(0));
      i += 1;
    }
  }
  return new TextDecoder('utf-8', { ignoreBOM: true }).decode(new Uint8Array(bytes));
}

// `--- a/x`, `+++ b/x` or `/dev/null`, with the tab git adds after a name that holds a space.
function headerPath(rest: string): string | undefined {
  const name = unquote(rest.replace(/\t$/, ''));
  if (name === '/dev/null') return undefined;
  return name.replace(/^[ab]\//, '');
}

// `diff --git a/x b/x`; quoted names come as `"a/..." "b/..."`. For a new file read through --no-index it is `a/dev/null b/x`.
function gitHeaderPath(rest: string): string {
  const m = /(?:^|\s)("(?:[^"\\]|\\.)*")\s*$/.exec(rest);
  if (m?.[1]) return unquote(m[1]).replace(/^b\//, '');
  // `a/P b/P` names one path twice; split it in the middle, so a folder named `x b` (`a/x b/f b/x b/f`) is not cut at its own " b/".
  // Only a rename or the `--no-index` form (`a/dev/null b/x`) has two different names; those take the last " b/" (a rename's name
  // comes from `rename to` anyway).
  const half = (rest.length - 5) / 2;
  if (rest.startsWith('a/') && Number.isInteger(half) && half > 0 && rest.slice(2 + half, 5 + half) === ' b/'
    && rest.slice(2, 2 + half) === rest.slice(5 + half)) return rest.slice(5 + half);
  const at = rest.lastIndexOf(' b/');
  return at >= 0 ? rest.slice(at + 3) : rest;
}

// Git separates patch records with LF; a hunk heading can contain other line separators.
const HUNK = /^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@ ?([^\n]*)$/;

/** What stands behind a hunk header's numbers (the function it is in, often nothing); undefined for a header that cannot be read. */
export const hunkName = (header: string): string | undefined => HUNK.exec(header)?.[5]?.trim();

// One file's change as a conversation shows it: the hunks of a diff with or without git's `diff --git` line (a chat agent's diff
// starts at `---`), counted. Headers are skipped; lines before the first `@@` are not part of the change.
export function parseHunks(text: string): Pick<DiffFile, 'added' | 'removed' | 'lines'> {
  const out: Pick<DiffFile, 'added' | 'removed' | 'lines'> = { added: 0, removed: 0, lines: [] };
  let inHunk = false;
  // Line numbers follow the hunk header (`@@ -old,n +new,n @@`); a header that cannot be read leaves its lines unnumbered.
  let oldNo: number | undefined;
  let newNo: number | undefined;
  let oldLeft = 0;
  let newLeft = 0;
  for (const raw of text.split('\n')) {
    const cr = raw.endsWith('\r');
    const line = cr ? raw.slice(0, -1) : raw;
    if (line.startsWith('@@')) {
      inHunk = true;
      out.lines.push({ kind: 'hunk', text: line });
      const m = HUNK.exec(line);
      oldNo = m ? Number(m[1]) : undefined;
      newNo = m ? Number(m[3]) : undefined;
      oldLeft = m ? Number(m[2] ?? 1) : Infinity;
      newLeft = m ? Number(m[4] ?? 1) : Infinity;
    } else if (line.startsWith('diff --git ')) {
      inHunk = false;
    } else if (!inHunk) {
      continue;
    } else if (newLeft > 0 && line.startsWith('+')) {
      out.added++;
      newLeft--;
      out.lines.push({ kind: 'add', text: line.slice(1), ...(cr ? { cr } : {}), ...(newNo !== undefined ? { newNo: newNo++ } : {}) });
    } else if (oldLeft > 0 && line.startsWith('-')) {
      out.removed++;
      oldLeft--;
      out.lines.push({ kind: 'del', text: line.slice(1), ...(cr ? { cr } : {}), ...(oldNo !== undefined ? { oldNo: oldNo++ } : {}) });
    } else if (oldLeft > 0 && newLeft > 0 && line.startsWith(' ')) {
      oldLeft--;
      newLeft--;
      out.lines.push({ kind: 'ctx', text: line.slice(1), ...(cr ? { cr } : {}), ...(oldNo !== undefined ? { oldNo: oldNo++ } : {}), ...(newNo !== undefined ? { newNo: newNo++ } : {}) });
    }
  }
  return out;
}

// A link (120000) or a submodule (160000) in a record's headers.
const SPECIAL_MODE = /^(?:index [0-9a-f]+\.\.[0-9a-f]+|(?:new|deleted) file mode|(?:old|new) mode) 1[26]0000$/;

export function parseDiff(text: string, cut = isTruncated(text)): DiffFile[] {
  const files: DiffFile[] = [];
  let cur: DiffFile | undefined;
  let hunk: DiffHunk | undefined;
  let oldNo = 0;
  let newNo = 0;
  let oldLeft = 0;
  let newLeft = 0;
  const lines = text.split('\n');
  const tail = lines.at(-1);
  // The byte cap can cut a record in half. If it is the next file's header, the preceding file is complete.
  const cutAtNextFile = cut && tail?.startsWith('diff --git ');
  if (cut || tail === '') lines.pop();
  for (const line of lines) {
    const cr = line.endsWith('\r');
    const raw = cr ? line.slice(0, -1) : line;
    if (raw.startsWith('diff --git ')) {
      cur = { path: gitHeaderPath(raw.slice('diff --git '.length)), status: 'modified', binary: false, added: 0, removed: 0, lines: [], hunks: [] };
      files.push(cur);
      hunk = undefined;
      continue;
    }
    if (!cur) continue;
    const inHunk = hunk !== undefined && (oldLeft > 0 || newLeft > 0);
    if (raw.startsWith('@@')) {
      const m = HUNK.exec(raw);
      if (!m) continue;
      hunk = {
        oldStart: Number(m[1]), oldLines: m[2] === undefined ? 1 : Number(m[2]),
        newStart: Number(m[3]), newLines: m[4] === undefined ? 1 : Number(m[4]),
        section: m[5] ?? '', at: cur.lines.length,
      };
      cur.hunks.push(hunk);
      cur.lines.push({ kind: 'hunk', text: raw });
      oldNo = hunk.oldStart;
      newNo = hunk.newStart;
      oldLeft = hunk.oldLines;
      newLeft = hunk.newLines;
    } else if (inHunk && raw.startsWith('+')) {
      cur.added++;
      cur.lines.push({ kind: 'add', text: raw.slice(1), newNo: newNo++, ...(cr ? { cr } : {}) });
      newLeft--;
    } else if (inHunk && raw.startsWith('-')) {
      cur.removed++;
      cur.lines.push({ kind: 'del', text: raw.slice(1), oldNo: oldNo++, ...(cr ? { cr } : {}) });
      oldLeft--;
    } else if (inHunk && (raw.startsWith(' ') || raw === '')) {
      // An empty line inside a hunk is an unchanged empty line whose leading space was trimmed on the way.
      cur.lines.push({ kind: 'ctx', text: raw.slice(1), oldNo: oldNo++, newNo: newNo++, ...(cr ? { cr } : {}) });
      oldLeft--;
      newLeft--;
    } else if (raw.startsWith('\\')) {
      const last = cur.lines[cur.lines.length - 1];
      if (last && last.kind !== 'hunk') {
        last.noEol = true;
        // Git inserts a record separator before this marker; any preceding CR belongs to the text.
        if (last.cr) {
          last.text += '\r';
          delete last.cr;
        }
      }
    } else if (hunk === undefined) {
      // File headers, before the first hunk.
      if (SPECIAL_MODE.test(raw)) cur.special = true;
      if (raw.startsWith('new file mode')) cur.status = 'added';
      else if (raw.startsWith('deleted file mode')) cur.status = 'deleted';
      else if (raw.startsWith('rename from ')) { cur.oldPath = unquote(raw.slice('rename from '.length)); cur.status = 'renamed'; }
      else if (raw.startsWith('rename to ')) { cur.path = unquote(raw.slice('rename to '.length)); cur.status = 'renamed'; }
      else if (raw.startsWith('copy to ')) { cur.path = unquote(raw.slice('copy to '.length)); cur.status = 'added'; cur.copy = true; }
      // The name comes from the header, not from this line: `Binary files a/x and b/y differ` cannot be split where a name itself
      // holds " and " (`b/Terms and Conditions.pdf`).
      else if (raw.startsWith('Binary files ') || raw === 'GIT binary patch') cur.binary = true;
      else if (raw.startsWith('+++ ')) {
        // `+++ /dev/null`: the file is gone, and its name came from the `---` line. An emptied file (`@@ -1,3 +0,0 @@`) keeps its name.
        const p = headerPath(raw.slice(4));
        if (p === undefined) cur.status = 'deleted'; else cur.path = p;
      }
      else if (raw.startsWith('--- ')) {
        const p = headerPath(raw.slice(4));
        if (p === undefined) cur.status = 'added';
        // A copy or rename already names its destination; keep it even if the `+++` line was cut off.
        else if (cur.status !== 'renamed' && cur.status !== 'added') cur.path = p;
      }
    }
  }
  if (cut && !cutAtNextFile && cur) cur.partial = true;
  return joinTypeChanges(files);
}

// Git writes a file that became a link (or the other way round) as two records of one name: the old one deleted, the new one added.
// It is one changed file: the old lines, then the new ones.
function joinTypeChanges(files: DiffFile[]): DiffFile[] {
  const out: DiffFile[] = [];
  for (const f of files) {
    const was = out.at(-1);
    if (!was || was.path !== f.path || was.status !== 'deleted' || f.status !== 'added') { out.push(f); continue; }
    const shift = was.lines.length;
    out[out.length - 1] = {
      path: f.path, status: 'modified', binary: was.binary || f.binary, special: true,
      added: was.added + f.added, removed: was.removed + f.removed,
      lines: was.lines.concat(f.lines),
      hunks: [...was.hunks, ...f.hunks.map((h) => ({ ...h, at: h.at + shift }))],
      ...(was.partial || f.partial ? { partial: true } : {}),
    };
  }
  return out;
}

/** One row of the side-by-side view: the old line on the left, the new one on the right, or a hunk heading across both. */
export interface SplitRow { left?: DiffLine; right?: DiffLine; hunk?: DiffLine }

/** Unchanged lines on both sides; within a run of changes each deleted line faces the added line at the same position. */
export function splitRows(lines: DiffLine[]): SplitRow[] {
  const rows: SplitRow[] = [];
  let dels: DiffLine[] = [];
  let adds: DiffLine[] = [];
  const flush = () => {
    for (let i = 0; i < Math.max(dels.length, adds.length); i++) rows.push({ left: dels[i], right: adds[i] });
    dels = [];
    adds = [];
  };
  for (const l of lines) {
    if (l.kind === 'del') {
      if (adds.length > 0) flush();
      dels.push(l);
    } else if (l.kind === 'add') {
      adds.push(l);
    } else {
      flush();
      rows.push(l.kind === 'hunk' ? { hunk: l } : { left: l, right: l });
    }
  }
  flush();
  return rows;
}

/** For each line of a run of changes, the line it replaces or is replaced by (the same position in the facing run), if any. */
export function pairedLines(lines: DiffLine[]): Map<DiffLine, DiffLine> {
  const pairs = new Map<DiffLine, DiffLine>();
  for (const r of splitRows(lines)) {
    if (r.left && r.right && r.left !== r.right) {
      pairs.set(r.left, r.right);
      pairs.set(r.right, r.left);
    }
  }
  return pairs;
}

/** Changed lines whose text is the same on both sides and only the line ending differs (LF and CR LF): each pair counts once. */
export function lineEndingOnly(lines: DiffLine[], pairs: Map<DiffLine, DiffLine> = pairedLines(lines)): number {
  let n = 0;
  for (const l of lines) {
    const p = l.kind === 'del' ? pairs.get(l) : undefined;
    if (p && !l.noEol && !p.noEol && p.text === l.text && !!p.cr !== !!l.cr) n++;
  }
  return n;
}

function splitsCodePoint(text: string, at: number): boolean {
  const high = text.charCodeAt(at - 1);
  const low = text.charCodeAt(at);
  return high >= 0xd800 && high <= 0xdbff && low >= 0xdc00 && low <= 0xdfff;
}

/** The part of `a` that differs from `b`, as [start, end) after their common start and common end; undefined when equal. */
export function changedSpan(a: string, b: string): [number, number] | undefined {
  if (a === b) return undefined;
  let start = 0;
  while (start < a.length && start < b.length && a[start] === b[start]) start++;
  let end = 0;
  while (end < a.length - start && end < b.length - start && a[a.length - 1 - end] === b[b.length - 1 - end]) end++;
  if (splitsCodePoint(a, start) || splitsCodePoint(b, start)) start--;
  if (splitsCodePoint(a, a.length - end) || splitsCodePoint(b, b.length - end)) end--;
  return [start, a.length - end];
}

export interface FolderGroup { folder: string; files: DiffFile[] }

/** Files by folder: the top folder first, then folders by name; files by name inside each. Files kept private (secret, ADR-0080) come
 *  last: after the others in their folder, and a folder holding only such files after every other folder. */
export function byFolder(files: DiffFile[]): FolderGroup[] {
  const groups = new Map<string, DiffFile[]>();
  for (const f of files) {
    const at = f.path.lastIndexOf('/');
    const folder = at >= 0 ? f.path.slice(0, at) : '';
    groups.set(folder, [...(groups.get(folder) ?? []), f]);
  }
  const hiddenOnly = (list: DiffFile[]) => list.every((f) => f.secret);
  return [...groups.entries()]
    .sort(([a, la], [b, lb]) => Number(hiddenOnly(la)) - Number(hiddenOnly(lb)) || (a === '' ? -1 : b === '' ? 1 : a.localeCompare(b)))
    .map(([folder, list]) => ({ folder, files: [...list].sort((x, y) => Number(!!x.secret) - Number(!!y.secret) || baseName(x.path).localeCompare(baseName(y.path))) }));
}

/** The file the review screen opens on: the first one in list order that is not kept private (a private file has nothing to show)
 *  and whose change was read, else the first not kept private, or the first of all when every file is private. */
export function firstVisible(files: DiffFile[]): string | undefined {
  const all = byFolder(files).flatMap((g) => g.files);
  return (all.find((f) => !f.secret && !f.unread) ?? all.find((f) => !f.secret) ?? all[0])?.path;
}

export function baseName(path: string): string {
  return path.slice(path.lastIndexOf('/') + 1);
}

/** Unchanged lines of the new file that a diff leaves out: before hunk `before` (or after the last hunk when `before` equals the
 *  number of hunks, up to the end of the file: `to` is Infinity). `offset` turns a new line number into the old one. */
export interface Gap { before: number; from: number; to: number; offset: number }

// The last line of the new (or old) file a hunk covers; a hunk with no new lines sits after line `start`.
const endOf = (start: number, count: number) => (count === 0 ? start : start + count - 1);
const startOf = (start: number, count: number) => (count === 0 ? start + 1 : start);

export function gapsOf(file: DiffFile): Gap[] {
  if (file.binary || file.special || file.status === 'added' || file.status === 'deleted' || file.hunks.length === 0) return [];
  const gaps: Gap[] = [];
  let newEnd = 0;
  let oldEnd = 0;
  file.hunks.forEach((h, i) => {
    const from = newEnd + 1;
    const to = startOf(h.newStart, h.newLines) - 1;
    if (to >= from) gaps.push({ before: i, from, to, offset: oldEnd - newEnd });
    newEnd = endOf(h.newStart, h.newLines);
    oldEnd = endOf(h.oldStart, h.oldLines);
  });
  if (!file.partial) gaps.push({ before: file.hunks.length, from: newEnd + 1, to: Infinity, offset: oldEnd - newEnd });
  return gaps;
}

/** Does the file as read now still hold the new side of this diff where the diff says? If not, it changed after the diff was read. */
export function matchesFile(file: DiffFile, fileLines: string[]): boolean {
  return file.lines.every((l) => l.newNo === undefined || (l.kind !== 'add' && l.kind !== 'ctx') || fileLines[l.newNo - 1] === l.text);
}

/** The text of a file as lines, the way the diff numbers them. */
export function fileLines(text: string): string[] {
  const lines = text.split(/\r?\n/);
  if (lines.at(-1) === '') lines.pop();
  return lines;
}

/** The unchanged lines of `gap`, numbered on both sides, from the current file's lines. */
export function gapLines(gap: Gap, lines: string[]): DiffLine[] {
  const out: DiffLine[] = [];
  for (let n = gap.from; n <= Math.min(gap.to, lines.length); n++) out.push({ kind: 'ctx', text: lines[n - 1] ?? '', newNo: n, oldNo: n + gap.offset });
  return out;
}

export interface ChangeCounts { all: number; added: number; modified: number; deleted: number; renamed: number }

export function countByStatus(files: DiffFile[]): ChangeCounts {
  const c: ChangeCounts = { all: files.length, added: 0, modified: 0, deleted: 0, renamed: 0 };
  for (const f of files) c[f.status]++;
  return c;
}

/** Is `b` the same change as `a` (the same lines, in the same order)? Used to tell whether a file read now still belongs to the
 *  diff on screen: a change inside a folded region leaves the diff's own lines in place but changes the file's diff. */
export function sameChange(a: DiffFile, b: DiffFile | undefined): boolean {
  return !!b && a.lines.length === b.lines.length && a.lines.every((line, i) => {
    const current = b.lines[i];
    return current?.kind === line.kind && current.text === line.text
      && !!current.cr === !!line.cr && !!current.noEol === !!line.noEol;
  });
}
