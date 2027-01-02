import { searchFold } from '../searchFold';
import { Fragment, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent, type ReactNode } from 'react';
import { t } from '../i18n';
import { codeLines, hasHidden, visible as visibleText } from '../net/hidden';
import { decodeText } from '../net/files';
import { markRanges } from '../net/highlight';
import { useHighlightedFile, useHighlightedLines } from '../highlight/useHighlight';
import {
  baseName, byFolder, firstVisible, readDiff, changedSpan, lineEndingOnly, countByStatus, diffCut, fileLines, gapLines, gapsOf, matchesFile, namesAll, pairedLines, parseDiff,
  sameChange, splitRows, hasLineCounts, lineTotals, type DiffFile, type DiffLine, type DiffSource, type DiffStatus, type Gap,
} from '../net/diff';
import { diffBytes, useReadAgain } from '../net/readAgain';
import { Rounds } from '../net/rounds';
import { Icon } from './Icon';
import { pathMenu } from './pathMenu';
import { Resizer } from './Resizer';
import { FilterField, SegmentedControl } from './kit';

// The review screen's body (docs/ux/review.md): the changed files on the left, grouped by folder and filterable; one file at a time
// on the right, unified or side by side, with the unchanged lines between hunks folded and shown on request from the file as it is
// now. Read-only. One file is drawn at a time, and a very long one in parts, so a 512 KiB diff never becomes one huge page.

type Filter = 'all' | DiffStatus;
type Layout = 'unified' | 'split';
type FileText = string[] | 'loading' | 'failed' | 'stale';

const LAYOUT_KEY = 'agora.changes.layout';
const ROW_LIMIT = 3000; // rows drawn before "Show all"
// "Show all" past ROW_LIMIT draws a window of fixed-height rows (one line each, no wrapping): px per row (text-xs, leading-5) and rows
// drawn beyond each edge of the view.
const PART_ROWS = 100; // a preview longer than PARTS_FROM rows is drawn in groups of this many
const PARTS_FROM = 500;
const ROW_REM = 1.25; // leading-5: a row is 1.25 rem, 20 px at the default size and more with a larger text scale (Large text)
const HUNK_REM = 0.25; // what a hunk heading (py-0.5) is taller than a row
const OVERSCAN = 40;
const SPAN_LIMIT = 2000; // longest line whose changed part is marked

const readLayout = (): Layout => { try { return localStorage.getItem(LAYOUT_KEY) === 'split' ? 'split' : 'unified'; } catch { return 'unified'; } };
const saveLayout = (l: Layout) => { try { localStorage.setItem(LAYOUT_KEY, l); } catch { /* a private window keeps it for this view only */ } };

const STATUS_CLASS: Record<DiffStatus, string> = { added: 'text-finished', deleted: 'text-removed', modified: 'text-working', renamed: 'text-accent' };

export function StatusBadge({ status }: { status: DiffStatus }) {
  return <span className={`w-4 flex-none text-center font-mono text-xs font-bold ${STATUS_CLASS[status]}`} title={t(`changes-status-${status}`)}>{t(`changes-badge-${status}`)}</span>;
}

export function Counts({ added, removed }: { added: number; removed: number }) {
  return <span className="flex-none font-mono text-xs">
    <span className="sr-only">{t('changes-line-counts', { added, removed })}</span>
    <span aria-hidden="true"><span className="text-finished">+{added}</span> <span className="text-removed">−{removed}</span></span>
  </span>;
}

export function ChangesView({ load, read, changed, mark, since }: {
  /** The workspace's diff against HEAD; with a path, the diff of that one file. */
  load: (path?: string) => Promise<DiffSource>;
  /** The file as it is now, to show unchanged lines the diff leaves out. */
  read?: (path: string) => Promise<Uint8Array>;
  /** How many files the node counts as changed: says how many a diff cut at 512 KiB leaves out. */
  changed?: number;
  /** Moves when lines of the folder's changes or its last commit do, also while the number of files stays (`changesMark`). */
  mark?: string;
  /** When the agent's state last changed (it ended its turn, say; 0 while its machine is away): the changes may be others then, with the
   *  same count. */
  since?: number;
}) {
  // `named`: the node named every changed file (ADR-0071), so a file the cut text does not reach is in the list, marked unread.
  const [diff, setDiff] = useState<{ files: DiffFile[]; truncated: boolean; named: boolean } | 'loading' | 'failed'>('loading');
  const [round, setRound] = useState(0);
  // The machine has other changes now than the ones on screen (F518759). They are not swapped under the reader: a line says so.
  const [newer, setNewer] = useState(false);
  const shownSource = useRef<{ key: string; files: number } | undefined>(undefined);
  const [selected, setSelected] = useState<string | undefined>();
  const [filter, setFilter] = useState<Filter>('all');
  const [query, setQuery] = useState('');
  const [layout, setLayoutState] = useState<Layout>(readLayout);
  const [wrap, setWrap] = useState(false);
  const [listWidth, setListWidth] = useState(288);
  const [listMax, setListMax] = useState(560);
  const fileList = useRef<HTMLDivElement>(null);
  const [closedFolders, setClosedFolders] = useState<Set<string>>(new Set());
  // Per file path: the gaps shown (by `Gap.before`), the whole file shown, the file's current text, a file loaded on its own.
  // Maps, not objects: a file may be named `constructor` or `__proto__`.
  const [opened, setOpened] = useState<Map<string, Set<number>>>(new Map());
  const [whole, setWhole] = useState<Set<string>>(new Set());
  const [texts, setTexts] = useState<Map<string, FileText>>(new Map());
  const [single, setSingle] = useState<Map<string, DiffFile | 'loading' | 'failed'>>(new Map());
  const [showAll, setShowAll] = useState<Set<string>>(new Set());
  const body = useRef<HTMLDivElement>(null);
  // The refresh a read belongs to: a read that completes after a refresh (with success or failure) is dropped.
  const [rounds] = useState(() => new Rounds());
  const { turn, reading: telling } = useReadAgain(changed, mark, since);

  useEffect(() => {
    setFilter('all');
    setQuery('');
    setClosedFolders(new Set());
    setShowAll(new Set());
  }, [load]);

  useEffect(() => {
    let live = true;
    rounds.next();
    setDiff('loading');
    setNewer(false);
    shownSource.current = undefined;
    telling(load(), diffBytes).then(
      (text) => {
        if (!live) return;
        const files = readDiff(text);
        shownSource.current = { key: sourceKey(text), files: files.length };
        setDiff({ files, truncated: diffCut(text), named: namesAll(text) });
        setSelected((s) => (s !== undefined && files.some((f) => f.path === s) ? s : firstVisible(files)));
      },
      () => { if (live) setDiff('failed'); },
    );
    setOpened(new Map());
    setWhole(new Set());
    setTexts(new Map());
    setSingle(new Map());
    return () => { live = false; rounds.next(); };
  }, [load, round, rounds, telling]);
  const failed = useRef(false);
  failed.current = diff === 'failed';
  const newerNow = useRef(newer);
  newerNow.current = newer;
  const told = useRef(turn);
  useEffect(() => {
    if (told.current === turn) return;
    told.current = turn;
    const before = shownSource.current;
    if (failed.current) { setRound((r) => r + 1); return; } // its machine was away, say: back now
    if (before === undefined || newerNow.current) return; // being read now, or the line says so already until the person reads again
    let live = true;
    telling(load(), diffBytes).then((now) => {
      if (!live || shownSource.current !== before) return;
      if (sourceKey(now) === before.key) setNewer(false);
      else if (before.files === 0) setRound((r) => r + 1); // "No changes" has nothing to keep
      else setNewer(true);
    }, () => {});
    return () => { live = false; };
  }, [turn, load, telling]);

  const setLayout = (l: Layout) => { setLayoutState(l); saveLayout(l); };
  const files = diff === 'loading' || diff === 'failed' ? [] : diff.files;
  const counts = useMemo(() => countByStatus(files), [files]);
  const visible = useMemo(() => {
    const q = searchFold(query.trim());
    return files.filter((f) => (filter === 'all' || f.status === filter) && (!q || searchFold(f.path).includes(q) || searchFold(f.oldPath ?? '').includes(q)));
  }, [files, filter, query]);
  const groups = useMemo(() => byFolder(visible), [visible]);
  const order = useMemo(() => groups.flatMap((g) => g.files.map((f) => f.path)), [groups]);
  const missingFiles = typeof diff === 'object' && diff.truncated && !diff.named;
  const totals = useMemo(() => lineTotals(files, missingFiles), [files, missingFiles]);

  const listed = files.find((f) => f.path === selected);
  const loaded = selected !== undefined ? single.get(selected) : undefined;
  const file = loaded && loaded !== 'loading' && loaded !== 'failed' ? loaded : listed;

  // A file read on its own (one cut off, or one the cut text did not reach), as the list counts it.
  const readAlone = (path: string): DiffFile | undefined => { const x = single.get(path); return x && x !== 'loading' && x !== 'failed' ? x : undefined; };

  const select = useCallback((path: string | undefined) => {
    setSelected(path);
    // A file reached with the keys inside a closed folder opens that folder, so the selection is never hidden.
    if (path !== undefined) {
      const folder = path.includes('/') ? path.slice(0, path.lastIndexOf('/')) : '';
      setClosedFolders((c) => { if (!c.has(folder)) return c; const n = new Set(c); n.delete(folder); return n; });
    }
    body.current?.scrollTo({ top: 0 });
  }, []);
  // The same list can go from full height to eleven rem while a file is selected.
  // Limit the divider as well as the visible width, keeping the preferred width for a wider pane.
  useLayoutEffect(() => {
    const list = fileList.current;
    const pane = list?.parentElement;
    if (!list || !pane || typeof ResizeObserver === 'undefined') return;
    let height = list.clientHeight;
    const measure = () => {
      setListMax(Math.max(200, Math.min(560, Math.floor(pane.clientWidth / 2))));
      if (list.clientHeight < height) list.querySelector('[aria-selected=true]')?.scrollIntoView({ block: 'nearest' });
      height = list.clientHeight;
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(pane);
    observer.observe(list);
    return () => observer.disconnect();
  }, [files.length]);
  const shownListWidth = Math.min(listWidth, listMax);
  // The selected file stays in view in the list; after the render, since its folder may just have been opened.
  useEffect(() => {
    if (selected !== undefined) fileList.current?.querySelector('[aria-selected=true]')?.scrollIntoView({ block: 'nearest' });
  }, [selected, closedFolders]);
  // The selection as the list shows it: none while its folder is closed (its option is not drawn).
  const folderOf = (path: string) => (path.includes('/') ? path.slice(0, path.lastIndexOf('/')) : '');
  const activeOption = selected !== undefined && order.includes(selected) && !closedFolders.has(folderOf(selected)) ? optionId(selected) : undefined;
  const step = (by: number) => {
    if (order.length === 0) return;
    const at = selected !== undefined ? order.indexOf(selected) : -1;
    select(order[Math.min(order.length - 1, Math.max(0, at < 0 ? 0 : at + by))]);
  };

  // The file as it is now, for its unchanged lines. Those lines belong to the diff on screen only if the file has not changed since:
  // the file is read first, then its own diff again, and a diff that differs from the one shown (a change anywhere, folded regions
  // included) marks the text stale. A change made and undone between the two reads goes unnoticed; it leaves the same file.
  // A renamed file is not read again: a diff of the new name alone cannot pair it with the old one and shows it as new, so only the
  // weaker check against the diff's own lines (`matchesFile`) applies. A path the second diff does not name at all (a folder
  // selected inside a repository lists tracked files from the repository's top) is a failed read, not a changed file.
  const fetchText = useCallback((f: DiffFile): void => {
    if (!read) return;
    const path = f.path;
    const put = rounds.bind((v: FileText) => setTexts((x) => new Map(x).set(path, v)));
    setTexts((x) => { const v = x.get(path); return v && v !== 'failed' ? x : new Map(x).set(path, 'loading'); });
    read(path)
      .then(async (bytes): Promise<FileText> => {
        const text = decodeText(bytes);
        if (text === undefined) return 'failed';
        if (f.status === 'renamed') return fileLines(text);
        const now = readDiff(await load(path)).find((x) => x.path === path);
        if (!now) return 'failed';
        return sameChange(f, now) ? fileLines(text) : 'stale';
      })
      .then(put, () => put('failed'));
  }, [read, load, rounds]);
  // Also checked against the diff's own lines, which needs no second read.
  const textOf = (f: DiffFile): FileText | undefined => {
    const x = texts.get(f.path);
    return Array.isArray(x) && !matchesFile(f, x) ? 'stale' : x;
  };
  const needsText = (f: DiffFile) => { const x = texts.get(f.path); return x === undefined || x === 'failed'; };
  const openGap = (f: DiffFile, gap: Gap) => {
    setOpened((o) => new Map(o).set(f.path, new Set(o.get(f.path)).add(gap.before)));
    if (needsText(f)) fetchText(f);
  };
  const toggleWhole = (f: DiffFile) => {
    setWhole((w) => { const n = new Set(w); if (n.has(f.path)) n.delete(f.path); else n.add(f.path); return n; });
    if (needsText(f)) fetchText(f);
  };
  const loadSingle = (path: string) => {
    const put = rounds.bind((v: DiffFile | 'failed') => setSingle((s) => new Map(s).set(path, v)));
    setSingle((s) => new Map(s).set(path, 'loading'));
    load(path).then(
      (text) => {
        const f = readDiff(text).find((x) => x.path === path);
        // An answer that only names the file again brought nothing to show: say so, never the same button once more.
        put(f && !f.partial && (!f.unread || f.binary) ? f : 'failed');
      },
      () => put('failed'),
    );
  };

  const onKey = (e: KeyboardEvent<HTMLDivElement>) => {
    // The window's one-letter shortcuts (`n`, the next agent that needs you) must not act behind this view.
    if (!e.ctrlKey && !e.metaKey && !e.altKey && e.key.length === 1) e.stopPropagation();
    const el = e.target as HTMLElement;
    if (el.closest('input, textarea, select, [contenteditable="true"]') || e.altKey || e.ctrlKey || e.metaKey) return;
    if (e.key === 'j') { e.preventDefault(); step(1); }
    else if (e.key === 'k') { e.preventDefault(); step(-1); }
  };
  const onListKey = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.key === 'ArrowDown') { e.preventDefault(); step(1); }
    else if (e.key === 'ArrowUp') { e.preventDefault(); step(-1); }
    else if (e.key === 'Home') { e.preventDefault(); select(order[0]); }
    else if (e.key === 'End') { e.preventDefault(); select(order[order.length - 1]); }
  };

  if (diff === 'loading') return <p className="muted p-4" aria-busy="true">{t('start-loading')}</p>;
  if (diff === 'failed') return <div className="p-4"><p role="alert">{t('diff-failed')}</p><button type="button" className="button" onClick={() => setRound((r) => r + 1)}>{t('changes-refresh')}</button></div>;
  if (files.length === 0) return <div className="flex items-center gap-3 p-4"><p className="muted m-0">{t('changes-none')}</p><button type="button" className="ide-iconbtn" onClick={() => setRound((r) => r + 1)} aria-label={t('changes-refresh')} title={t('changes-refresh')}><Icon name="restore" /></button></div>;

  const at = selected !== undefined ? order.indexOf(selected) : -1;
  // A long change shown whole is drawn as a window of one-line rows (FileBody), where wrapping cannot apply.
  const windowed = !!file && showAll.has(file.path) && file.lines.length > ROW_LIMIT;
  const filters: Filter[] = ['all', 'modified', 'added', 'deleted', 'renamed'];

  return (
    <div className="@container/changes h-full min-h-0"><div className="flex h-full min-h-0 flex-col @max-[20.5rem]/changes:overflow-y-auto" onKeyDown={onKey}>
      <div className="ide-bar flex-none flex-wrap gap-y-1.5 border-b py-1.5">
        <span className="me-1 text-xs text-muted">{t('changes-summary', { count: files.length })} {totals.counted > 0 && <><Counts {...totals} />{totals.incomplete && <> · {t('changes-known-counts')}</>}</>}</span>
        <div role="radiogroup" aria-label={t('changes-filter')} className="flex flex-wrap items-center gap-1">
          {filters.filter((f) => f === 'all' || counts[f] > 0).map((f) => (
            <button key={f} type="button" role="radio" aria-checked={filter === f} onClick={() => setFilter(f)}
              className={`ide-chip cursor-pointer transition-colors duration-150 hover:text-ink ${filter === f ? 'border-accent text-ink' : ''}`}>
              {t(`changes-filter-${f}`)} <span className="font-mono">{counts[f]}</span>
            </button>
          ))}
        </div>
        <span className="flex-1" />
        <FilterField value={query} onChange={setQuery} label={t('changes-search')} className="w-44" />
        <SegmentedControl label={t('changes-layout')} value={layout} onChange={setLayout}
          items={(['unified', 'split'] as const).map((l) => ({ value: l, label: t(`changes-layout-${l}`) }))} />
        {layout === 'unified' && <button type="button" className="ide-iconbtn w-auto px-2 text-xs disabled:opacity-50" aria-pressed={wrap && !windowed} disabled={windowed}
          title={windowed ? t('changes-wrap-long') : undefined} onClick={() => setWrap((w) => !w)}>{t('changes-wrap')}</button>}
        <button type="button" className="ide-iconbtn" onClick={() => setRound((r) => r + 1)} aria-label={t('changes-refresh')} title={t('changes-refresh')}><Icon name="restore" /></button>
      </div>
      {newer && <p role="status" data-changes-newer="" className="m-0 flex flex-none flex-wrap items-center gap-2 border-b border-edge bg-tint-accent px-3 py-1.5 text-xs text-ink">
        {t('changes-newer')}<button type="button" className="button" onClick={() => setRound((r) => r + 1)}>{t('changes-refresh')}</button></p>}
      {(diff.truncated || (diff.named && files.some((f) => f.unread))) && <p role="status" className="m-0 flex-none border-b border-edge bg-tint-accent px-3 py-1.5 text-xs text-ink">{diff.named ? namedText(files, diff.truncated) : truncatedText(files.length, changed)}</p>}

      {/* On a phone 320 px wide, and with large text, the list and the tools fill the window: the whole view scrolls then, and the file keeps its own room. */}
      <div className="flex min-h-0 flex-1 flex-col @min-[40rem]/changes:flex-row @max-[20.5rem]/changes:flex-none">
        <div ref={fileList} role="listbox" tabIndex={0} aria-label={t('changes-list')} aria-activedescendant={activeOption}
          onKeyDown={onListKey} style={{ ['--list-w' as string]: `${shownListWidth}px` }}
          className="max-h-44 flex-none overflow-auto border-b border-line py-1 outline-none focus-visible:ring-1 focus-visible:ring-accent @min-[40rem]/changes:max-h-none @min-[40rem]/changes:w-[var(--list-w)] @min-[40rem]/changes:border-b-0">
          {groups.length === 0 && <p className="muted px-3 py-2">{t('changes-no-match')}</p>}
          {groups.map((g) => {
            const closed = closedFolders.has(g.folder);
            return (
              <div key={g.folder} role="group" aria-label={g.folder ? visibleText(g.folder) : t('changes-top-folder')}>
                {g.folder !== '' && (
                  <button type="button" className="ide-row text-xs text-muted" aria-expanded={!closed} tabIndex={-1}
                    onClick={() => setClosedFolders((c) => { const n = new Set(c); if (n.has(g.folder)) n.delete(g.folder); else n.add(g.folder); return n; })}>
                    <Icon name="chevron" className={`size-3 flex-none transition-transform duration-150 ${closed ? 'rtl:rotate-180' : 'rotate-90'}`} />
                    <Icon name="folder" className="size-3.5 flex-none" />
                    <span className="truncate font-mono" dir="ltr">{visibleText(g.folder)}</span>
                  </button>
                )}
                {!closed && g.files.map((f) => {
                  const counted = hasLineCounts(f) ? f : readAlone(f.path);
                  return (
                    <div key={f.path} id={optionId(f.path)} role="option" aria-selected={f.path === selected} aria-current={f.path === selected}
                      onClick={() => select(f.path)} {...pathMenu(f.path, { open: () => select(f.path), openLabel: 'files-menu-open-diff' })} title={visibleText(f.oldPath ? `${f.oldPath} → ${f.path}` : f.path)}
                      className={`ide-row cursor-pointer ${g.folder !== '' ? 'ps-7' : ''}`}>
                      <StatusBadge status={f.status} />
                      <span className={`min-w-0 flex-1 truncate font-mono text-xs ${f.status === 'deleted' ? 'text-muted line-through' : ''}`} dir="ltr">{visibleText(baseName(f.path))}</span>
                      {f.partial && <span className="text-xs text-muted" title={t('changes-partial')}>…</span>}
                      {f.secret && <span className="flex-none text-muted" title={t('changes-secret')}><Icon name="lock" className="size-3" /><span className="sr-only">{t('changes-secret')}</span></span>}
                      {f.unread && !readAlone(f.path) && <span className="flex-none text-xs text-muted" title={t('changes-unread')}>{t('changes-unread-mark')}</span>}
                      {counted && hasLineCounts(counted) ? <Counts {...counted} />
                        : f.binary ? <span className="flex-none text-xs text-muted">{t('changes-binary-mark')}</span> : null}
                    </div>
                  );
                })}
              </div>
            );
          })}
        </div>
        <div className="hidden @min-[40rem]/changes:block"><Resizer side="start" value={shownListWidth} min={200} max={listMax} onChange={setListWidth} /></div>

        <div className="@container/file flex min-h-0 min-w-0 flex-1 flex-col border-line @min-[40rem]/changes:border-s @max-[20.5rem]/changes:h-72 @max-[20.5rem]/changes:flex-none">
          {!file ? <p className="muted p-4">{t('changes-pick')}</p> : (
            <>
              <div className="ide-bar flex-none border-b py-1.5 max-md:@max-[23rem]/file:flex-wrap max-md:@max-[23rem]/file:gap-y-0 @max-[16.3rem]/file:flex-wrap @max-[16.3rem]/file:gap-x-1 @max-[16.3rem]/file:gap-y-0">
                <StatusBadge status={file.status} />
                {/* On a phone narrower than 390 px, and with large text, the name has the first line, and the counts and buttons the next. */}
                <span className="min-w-0 flex-1 truncate max-md:@max-[23rem]/file:basis-[calc(100%-3rem)] @max-[16.3rem]/file:basis-[calc(100%-3rem)] font-mono text-[0.8125rem]" dir="ltr" title={visibleText(file.path)}>
                  {file.path.includes('/') && <span className="text-muted">{visibleText(file.path.slice(0, file.path.lastIndexOf('/') + 1))}</span>}
                  <span className="font-semibold text-ink">{visibleText(baseName(file.path))}</span>
                  {file.oldPath && <span className="ms-2 text-xs text-muted">{t('changes-renamed-from', { name: visibleText(file.oldPath) })}</span>}
                </span>
                {hasLineCounts(listed ?? file) ? <Counts {...(listed ?? file)} /> : hasLineCounts(file) && <Counts {...file} />}
                {read && gapsOf(file).length > 0 && <button type="button" className="ide-iconbtn w-auto flex-none px-2 text-xs whitespace-nowrap @max-[16.3rem]/file:px-1" aria-pressed={whole.has(file.path)} onClick={() => toggleWhole(file)}>{t('changes-whole-file')}</button>}
                <button type="button" className="ide-iconbtn" disabled={at <= 0} onClick={() => step(-1)} aria-label={t('changes-prev')} title={`${t('changes-prev')} (k)`}><Icon name="chevron" className="-rotate-90" /></button>
                <button type="button" className="ide-iconbtn" disabled={at < 0 || at >= order.length - 1} onClick={() => step(1)} aria-label={t('changes-next')} title={`${t('changes-next')} (j)`}><Icon name="chevron" className="rotate-90" /></button>
              </div>
              <div ref={body} data-scroller role="region" aria-label={visibleText(file.path)} className="min-h-0 flex-1 overflow-auto bg-surface-0 focus-visible:-outline-offset-2"
                tabIndex={0 /* a long file is read with the keys too, and it takes the focus of Show all */}>
                <FileBody key={file.path} file={file} layout={layout} wrap={wrap || layout === 'split'} text={textOf(file)}
                  opened={whole.has(file.path) ? 'all' : opened.get(file.path) ?? NONE} canExpand={!!read} onOpenGap={(g) => openGap(file, g)}
                  showAll={showAll.has(file.path)} onShowAll={() => setShowAll((s) => new Set([...s, file.path]))}
                  single={selected !== undefined ? single.get(selected) : undefined} onLoadSingle={() => loadSingle(file.path)} onRetryText={() => fetchText(file)} />
              </div>
            </>
          )}
        </div>
      </div>
      <p className="m-0 hidden flex-none items-center gap-2 border-t border-line px-3 py-1 text-xs text-muted md:flex">
        <span className="ide-kbd">j</span><span className="ide-kbd">k</span>{t('changes-keys')}
      </p>
    </div></div>
  );
}

const NONE: Set<number> = new Set();
/** A read of the changes as one string, to tell two reads apart. */
const sourceKey = (d: DiffSource): string => JSON.stringify(d, (_, v: unknown) => (v instanceof Uint8Array ? [...v] : v));
// A diff cut at 512 KiB: how many files were read, and at least how many the node counts that are not listed. The node counts an
// untracked folder as one path where the diff lists each file in it, so for a workspace at its repository's top the difference is a
// floor. For a workspace that is a folder inside a repository the node's count covers the whole repository while the diff covers the
// folder, so it can overcount there (a node-side fix: status with the diff's pathspec).
export function truncatedText(listed: number, changed: number | undefined): string {
  return changed !== undefined && changed > listed
    ? t('changes-truncated-count', { count: listed, total: changed, min: changed - listed })
    : t('changes-truncated');
}
// From a node that names every changed file (ADR-0071): how many have no lines on screen (each can be read on its own), because the
// text was cut at 512 KiB or because the diff shows at most 50 new files git does not track.
export function namedText(files: readonly DiffFile[], cut: boolean): string {
  const unread = files.filter((f) => f.unread).length;
  if (unread === 0) return t('changes-truncated');
  if (cut) return t('changes-truncated-unread', { count: unread, total: files.length });
  // Nothing was cut, so a file git tracks has no lines because its machine could not open it (F518757).
  const shut = files.filter((f) => f.unread && f.status !== 'added').length;
  return [
    ...(unread > shut ? [t('changes-unread-count', { count: unread - shut, total: files.length })] : []),
    ...(shut > 0 ? [t('changes-shut-count', { count: shut })] : []),
  ].join(' ');
}
const optionId = (path: string) =>`changes-${encodeURIComponent(path).replace(/%/g, '_')}`;

type Segment = { kind: 'lines'; lines: DiffLine[] } | { kind: 'gap'; gap: Gap };

// The file as hunks and the unchanged lines around them: shown where opened (and the file could be read and still matches), folded
// otherwise.
export function segmentsOf(file: DiffFile, opened: Set<number> | 'all', text: FileText | undefined): Segment[] {
  const gaps = new Map(gapsOf(file).map((g) => [g.before, g]));
  const lines = Array.isArray(text) ? text : undefined;
  const out: Segment[] = [];
  const add = (ls: DiffLine[]) => {
    const last = out[out.length - 1];
    // A loop, not `push(...ls)`: a gap can hold more lines than a call takes arguments.
    if (last?.kind === 'lines') { for (const l of ls) last.lines.push(l); } else out.push({ kind: 'lines', lines: ls.slice() });
  };
  const gapAt = (i: number) => {
    const g = gaps.get(i);
    if (!g) return;
    if ((opened === 'all' || opened.has(i)) && lines) {
      const ls = gapLines(g, lines);
      if (ls.length > 0) add(ls);
    } else if (g.to !== Infinity || !lines || g.from <= lines.length) {
      out.push({ kind: 'gap', gap: g });
    }
  };
  file.hunks.forEach((h, i) => {
    gapAt(i);
    const end = file.hunks[i + 1]?.at ?? file.lines.length;
    const shown = opened === 'all' && lines ? file.lines.slice(h.at + 1, end) : file.lines.slice(h.at, end);
    add(shown);
  });
  gapAt(file.hunks.length);
  return out;
}

export function FileBody({ file, layout, wrap, text, opened, canExpand, onOpenGap, showAll, onShowAll, single, onLoadSingle, onRetryText }: {
  file: DiffFile; layout: Layout; wrap: boolean; text: FileText | undefined; opened: Set<number> | 'all'; canExpand: boolean;
  onOpenGap: (g: Gap) => void; showAll: boolean; onShowAll: () => void; single: DiffFile | 'loading' | 'failed' | undefined;
  onLoadSingle: () => void; onRetryText: () => void;
}) {
  const pairs = useMemo(() => pairedLines(file.lines), [file]);
  // A line changed from LF to CR LF (or back) looks the same on both sides: say so, or it reads as a change of nothing.
  const eolOnly = useMemo(() => lineEndingOnly(file.lines, pairs), [file, pairs]);
  // Syntax colours: each line of the diff on its own, and, once the file as it is now has been read (for unchanged lines), every
  // line of its new side from that whole-file pass, which knows about comments and strings that span lines.
  // W001 (t-583): every line is highlighted and drawn with its hidden and direction-changing characters as escapes (`Code`), so a
  // change reads the way it runs; the file then says it holds some.
  const lineTexts = useMemo(() => file.lines.map((l) => (l.kind === 'hunk' ? '' : visibleText(l.text))), [file]);
  const hidden = useMemo(() => file.lines.some((l) => hasHidden(l.text)), [file]);
  const lineHtml = useHighlightedLines(file.path, lineTexts);
  const shownText = useMemo(() => (Array.isArray(text) ? codeLines(text).shown : undefined), [text]);
  const fileHtml = useHighlightedFile(file.path, shownText);
  const index = useMemo(() => new Map(file.lines.map((l, i) => [l, i])), [file]);
  const htmlOf = (l: DiffLine): string | undefined =>
    fileHtml && l.newNo !== undefined && l.kind !== 'del' ? fileHtml[l.newNo - 1] : lineHtml[index.get(l) ?? -1];
  const segments = useMemo(() => segmentsOf(file, opened, text), [file, opened, text]);
  // A reduction, not `Math.max(...lines)`: a diff can hold more lines than a call takes arguments.
  const top = useMemo(() => file.lines.reduce((m, l) => Math.max(m, l.oldNo ?? 0, l.newNo ?? 0), Array.isArray(text) ? text.length : 0), [file, text]);
  const width = `calc(${Math.max(2, String(top).length)}ch + 1rem)`;
  // Groups not laid out yet have no width: the widest line of the preview sets it, so it does not grow while scrolling.
  const widest = useMemo(() => widestOf(segments, ROW_LIMIT), [segments]);
  // The preview's rows, from Show all until the last of them is taken away.
  const [leaving, setLeaving] = useState<ReactNode[]>();
  const gone = useCallback(() => setLeaving(undefined), []);
  // A new or deleted file has one side only: one column, and no hunk heading (`@@ -0,0 +1,7 @@` says nothing).
  const oneSided = file.status === 'added' || file.status === 'deleted';

  const notices: ReactNode[] = [];
  if (file.partial || (file.unread && !file.binary)) {
    notices.push(<div key="partial" className="flex flex-wrap items-center gap-2 border-b border-edge bg-tint-accent px-3 py-1.5 text-xs">
      <span>{t(file.unread ? 'changes-unread' : 'changes-partial')}</span>
      {single === 'loading' ? <span className="text-muted">{t('start-loading')}</span>
        : <button type="button" className="button" onClick={onLoadSingle}>{t('changes-load-file')}</button>}
      {single === 'failed' && <span role="alert" className="text-danger">{t('changes-load-file-failed')}</span>}
    </div>);
  }
  if (hidden) notices.push(<p key="hidden" role="note" className="m-0 border-b border-edge bg-tint-accent px-3 py-1.5 text-xs">{t('code-hidden-characters')}</p>);
  if (eolOnly > 0) notices.push(<p key="eol" role="note" className="m-0 border-b border-line px-3 py-1.5 text-xs text-muted">{t('changes-eol', { count: eolOnly })}</p>);
  if (text === 'stale') notices.push(<p key="stale" role="status" className="m-0 border-b border-edge bg-tint-accent px-3 py-1.5 text-xs">{t('changes-stale')}</p>);
  if (text === 'failed') notices.push(<p key="failed" role="alert" className="m-0 flex items-center gap-2 border-b border-line px-3 py-1.5 text-xs">{t('changes-gap-failed')}<button type="button" className="button" onClick={onRetryText}>{t('changes-retry')}</button></p>);

  if (file.secret) return <div role="note" className="flex items-start gap-2 p-4 text-muted"><Icon name="lock" className="mt-0.5 size-4" /><div><p className="m-0 font-semibold text-ink">{t('changes-secret')}</p><p className="m-0 text-xs">{t('files-secret')}</p></div></div>;
  if (file.binary) return <>{notices}<p className="muted p-4">{t('changes-binary')}</p></>;
  if (file.unread || (file.partial && file.hunks.length === 0)) return <>{notices}</>;
  if (file.hunks.length === 0) return <>{notices}<p className="muted p-4">{t(file.status === 'added' && !file.copy ? 'changes-empty-added' : file.status === 'deleted' ? 'changes-empty-deleted' : 'changes-no-lines')}</p></>;

  let budget = showAll ? Infinity : ROW_LIMIT;
  let total = 0;
  for (const s of segments) total += s.kind === 'lines' ? s.lines.length : 1;
  // Everything at once past ROW_LIMIT would hold the page for seconds (ADR-0022): only the rows in view are drawn.
  if (showAll && total > ROW_LIMIT) {
    return <>{notices}<WindowedRows key="rows" segments={segments} split={layout === 'split' && !oneSided} oneSided={oneSided} width={width} pairs={pairs}
      htmlOf={htmlOf} canExpand={canExpand} text={text} onOpenGap={onOpenGap} />
      {leaving && <Preview key="preview" leaving onGone={gone}>{leaving}</Preview>}</>;
  }
  const inParts = total > PARTS_FROM;
  const drawn: ReactNode[] = [];
  segments.forEach((s, i) => {
    if (budget <= 0) return;
    if (s.kind === 'gap') {
      budget--;
      const count = s.gap.to === Infinity ? undefined : s.gap.to - s.gap.from + 1;
      const label = count === undefined ? t('changes-gap-rest') : t('changes-gap', { count });
      drawn.push(canExpand && text !== 'stale'
        ? <button key={`g${i}`} type="button" onClick={() => onOpenGap(s.gap)} disabled={text === 'loading'}
            className="touch-row flex w-full items-center gap-2 border-y border-edge bg-surface-2 px-3 py-1 text-start font-sans text-xs text-muted transition-colors duration-150 hover:text-ink">
            <span aria-hidden>⋯</span>{text === 'loading' ? t('start-loading') : label}
          </button>
        : <div key={`g${i}`} className="border-y border-edge bg-surface-2 px-3 py-1 font-sans text-xs text-muted">⋯</div>);
      return;
    }
    const lines = (oneSided ? s.lines.filter((l) => l.kind !== 'hunk') : s.lines).slice(0, budget);
    budget -= lines.length;
    const rows = layout === 'split' && !oneSided
      ? splitRows(lines).map((r, j) => <SplitRowView key={j} row={r} pairs={pairs} width={width} htmlOf={htmlOf} />)
      : lines.map((l, j) => <UnifiedRow key={j} line={l} pairs={pairs} width={width} htmlOf={htmlOf} />);
    if (!inParts) { drawn.push(<Fragment key={`${layout}${i}`}>{rows}</Fragment>); return; }
    for (let at = 0; at < rows.length; at += PART_ROWS) {
      const part = rows.slice(at, at + PART_ROWS);
      // Wrapped, a row's height is not known before it is drawn, and a guess would move the place being read.
      drawn.push(wrap ? <div key={`${layout}${i}-${at}`}>{part}</div>
        : <div key={`${layout}${i}-${at}`} data-part="" className="[content-visibility:auto] print:[content-visibility:visible]"
            style={{ containIntrinsicBlockSize: `auto ${part.length * ROW_REM + lines.slice(at, at + PART_ROWS).filter((l) => l.kind === 'hunk').length * HUNK_REM}rem` }}>{part}</div>);
    }
  });

  return (
    <>
      {notices}
      <Preview key="preview" wrap={wrap} minWidth={inParts && !wrap ? `calc(${widest}ch + 2 * ${width} + 2.5rem)` : undefined}>{drawn}</Preview>
      {budget <= 0 && !showAll && total > ROW_LIMIT && (
        <div className="p-3"><button type="button" className="button" onClick={(e) => {
          // The button goes: the keys stay in the diff they were in.
          if (document.activeElement === e.currentTarget) e.currentTarget.closest<HTMLElement>('[data-scroller]')?.focus({ preventScroll: true });
          setLeaving(drawn);
          onShowAll();
        }}>{t('changes-show-all', { count: total })}</button></div>
      )}
    </>
  );
}

// The characters a code font draws two columns wide (East Asian wide and full-width ones, emoji), and those with no width of their own.
const WIDE = /[\u1100-\u115f\u2e80-\u303e\u3041-\ua4cf\uac00-\ud7a3\uf900-\ufaff\ufe30-\ufe6f\uff01-\uff60\uffe0-\uffe6\u{20000}-\u{3fffd}\p{Emoji_Presentation}]/u;
/** The width in columns of a line as drawn (`visibleText`); a tab ends at the next fourth column. */
export function columnsOf(shown: string): number {
  // eslint-disable-next-line no-control-regex -- the plain characters: the usual line has no other
  if (/^[\x20-\x7e]*$/.test(shown)) return shown.length;
  let columns = 0;
  for (const c of shown) columns += c === '\t' ? 4 - (columns % 4) : WIDE.test(c) ? 2 : /\p{M}/u.test(c) ? 0 : 1;
  return columns;
}

/** The widest line of the first `rows` rows. */
function widestOf(segments: Segment[], rows: number): number {
  let widest = 0;
  for (const s of segments) {
    if (rows <= 0) break;
    if (s.kind === 'gap') { rows--; continue; }
    for (const l of s.lines.slice(0, rows)) if (l.kind !== 'hunk') widest = Math.max(widest, columnsOf(visibleText(l.text)));
    rows -= s.lines.length;
  }
  return widest;
}

const LEAVE_PARTS = 3; // groups taken away at a time

// The rows drawn before Show all. A long preview is in groups (`data-part`) which the browser lays out only when they come near the view;
// find, selection and copy reach them all the same. After Show all the preview is out of sight at once and its groups go a few at a time:
// thousands of rows taken away in one go held the page (t-16092).
function Preview({ children, wrap = false, minWidth, leaving = false, onGone }: { children: ReactNode[]; wrap?: boolean; minWidth?: string; leaving?: boolean; onGone?: () => void }) {
  const [out, setOut] = useState(0);
  const left = children.length - out;
  useEffect(() => {
    if (!leaving) return;
    if (left <= 0) { onGone?.(); return; }
    const timer = setTimeout(() => setOut((n) => n + LEAVE_PARTS), 0);
    return () => clearTimeout(timer);
  }, [leaving, left, onGone]);
  if (leaving) return <div inert className="h-0 overflow-hidden [content-visibility:hidden]">{children.slice(0, Math.max(0, left))}</div>;
  return <div className={`font-mono text-xs leading-5 [tab-size:4] ${wrap ? 'w-full' : 'w-max min-w-full'}`} style={minWidth ? { minWidth: `max(100%, ${minWidth})` } : undefined} dir="ltr" data-wrap={wrap}>{children}</div>;
}

const ROW_BG: Record<DiffLine['kind'], string> = { add: 'bg-finished/12', del: 'bg-removed/12', ctx: '', hunk: 'bg-surface-2 text-muted' };
const MARK_BG: Record<'add' | 'del', string> = { add: 'diff-mark-add', del: 'diff-mark-del' };
// The left bar of a changed line, with the +/- glyph in it: removal is shape and red, never colour alone and never amber.
const ROW_BAR: Record<DiffLine['kind'], string> = { add: 'diff-bar-add', del: 'diff-bar-del', ctx: '', hunk: '' };

type HtmlOf = (l: DiffLine) => string | undefined;

type Item = { kind: 'gap'; gap: Gap } | { kind: 'line'; line: DiffLine } | { kind: 'row'; row: ReturnType<typeof splitRows>[number] };

// A long diff shown whole: every row one line high and unwrapped (scroll sideways instead), and only the rows near the view drawn,
// as the file browser does. The view scrolls in the review screen's body (`data-scroller`), which also holds the notices above.
function WindowedRows({ segments, split, oneSided, width, pairs, htmlOf, canExpand, text, onOpenGap }: {
  segments: Segment[]; split: boolean; oneSided: boolean; width: string; pairs: Map<DiffLine, DiffLine>; htmlOf: HtmlOf; canExpand: boolean;
  text: FileText | undefined; onOpenGap: (g: Gap) => void;
}) {
  const items = useMemo(() => {
    const out: Item[] = [];
    for (const s of segments) {
      if (s.kind === 'gap') { out.push({ kind: 'gap', gap: s.gap }); continue; }
      const lines = oneSided ? s.lines.filter((l) => l.kind !== 'hunk') : s.lines;
      if (split) for (const row of splitRows(lines)) out.push({ kind: 'row', row });
      else for (const line of lines) out.push({ kind: 'line', line });
    }
    return out;
  }, [segments, split, oneSided]);
  // The widest row sets the width once, so it does not change while scrolling.
  const widest = useMemo(() => items.reduce((w, it) => Math.max(w, it.kind === 'line' ? it.line.text.length
    : it.kind === 'row' ? Math.max(it.row.left?.text.length ?? 0, it.row.right?.text.length ?? 0) * 2 : 0), 0), [items]);
  const box = useRef<HTMLDivElement>(null);
  const [view, setView] = useState({ top: 0, height: 900, row: 20 });
  // A new layout can halve the row count and clamp scrolling: remeasure before painting that layout.
  useLayoutEffect(() => {
    const el = box.current;
    const scroller = el?.closest<HTMLElement>('[data-scroller]');
    if (!el || !scroller) return;
    let frame = 0;
    const measure = () => {
      frame = 0;
      const root = parseFloat(getComputedStyle(document.documentElement).fontSize) || 16;
      setView({ top: scroller.getBoundingClientRect().top - el.getBoundingClientRect().top, height: scroller.clientHeight, row: root * ROW_REM });
    };
    const onScroll = () => { if (!frame) frame = requestAnimationFrame(measure); };
    measure();
    scroller.addEventListener('scroll', onScroll, { passive: true });
    const ro = new ResizeObserver(onScroll);
    ro.observe(scroller);
    // A theme applied meanwhile (an attribute or style on the root) can change the text size, and with it the row height.
    const mo = new MutationObserver(onScroll);
    mo.observe(document.documentElement, { attributes: true });
    return () => { scroller.removeEventListener('scroll', onScroll); ro.disconnect(); mo.disconnect(); if (frame) cancelAnimationFrame(frame); };
  }, [split, items.length]);
  const ROW = view.row;
  const first = Math.max(0, Math.floor(view.top / ROW) - OVERSCAN);
  const last = Math.min(items.length, Math.ceil((view.top + view.height) / ROW) + OVERSCAN);
  const rows: ReactNode[] = [];
  for (let i = first; i < last; i++) {
    const it = items[i] as Item;
    let body: ReactNode;
    if (it.kind === 'gap') {
      const count = it.gap.to === Infinity ? undefined : it.gap.to - it.gap.from + 1;
      const label = count === undefined ? t('changes-gap-rest') : t('changes-gap', { count });
      body = canExpand && text !== 'stale'
        ? <button type="button" onClick={() => onOpenGap(it.gap)} disabled={text === 'loading'}
            className="flex h-full w-full items-center gap-2 bg-surface-2 px-3 text-start font-sans text-xs text-muted transition-colors duration-150 hover:text-ink">
            <span aria-hidden>⋯</span>{text === 'loading' ? t('start-loading') : label}
          </button>
        : <div className="h-full bg-surface-2 px-3 font-sans text-xs text-muted">⋯</div>;
    } else {
      body = it.kind === 'row'
        ? <SplitRowView row={it.row} pairs={pairs} width={width} htmlOf={htmlOf} />
        : <UnifiedRow line={it.line} pairs={pairs} width={width} htmlOf={htmlOf} />;
    }
    rows.push(<div key={i} className="overflow-hidden [&>*]:py-0!" style={{ height: ROW }}>{body}</div>);
  }
  return (
    <div ref={box} className="font-mono text-xs leading-5 [tab-size:4] w-max min-w-full" dir="ltr" data-wrap={false} data-windowed
      style={{ height: items.length * ROW, position: 'relative', minWidth: `calc(${widest}ch + 3 * ${width} + 4rem)` }}>
      <div style={{ transform: `translateY(${first * ROW}px)` }}>{rows}</div>
    </div>
  );
}

function Code({ line, pairs, htmlOf }: { line: DiffLine; pairs: Map<DiffLine, DiffLine>; htmlOf: HtmlOf }) {
  const other = pairs.get(line);
  // The text as drawn and highlighted (hidden characters as escapes, W001), so the changed span's offsets fit the highlighter's HTML.
  const shown = visibleText(line.text);
  const otherShown = other ? visibleText(other.text) : undefined;
  const span = (line.kind === 'add' || line.kind === 'del') && otherShown !== undefined && shown.length < SPAN_LIMIT && otherShown.length < SPAN_LIMIT
    ? worthMarking(shown, changedSpan(shown, otherShown)) : undefined;
  const marked = !!span && span[1] > span[0] && (line.kind === 'add' || line.kind === 'del');
  const markCls = line.kind === 'add' || line.kind === 'del' ? MARK_BG[line.kind] : '';
  const html = htmlOf(line);
  const text = shown || ' ';
  return (
    <>
      {html !== undefined
        // The highlighter's escaped text in its own tags, with the changed part marked by text offset.
        ? <span dangerouslySetInnerHTML={{ __html: (marked && span ? markRanges(html, [{ start: span[0], end: span[1], cls: markCls }]) : html) || ' ' }} />
        : marked && span
          ? <>{shown.slice(0, span[0])}<mark className={markCls}>{shown.slice(span[0], span[1])}</mark>{shown.slice(span[1])}</>
          : text}
      {line.noEol && <span className="ms-2 select-none font-sans text-xs text-muted" title={t('changes-no-eol')}>⏎̸</span>}
    </>
  );
}

// Mark the changed part of a line only when a real part of it stayed (leading indentation does not count); a line rewritten
// from scratch is shown as removed and added, without a mark over all of it.
function worthMarking(text: string, span: [number, number] | undefined): [number, number] | undefined {
  if (!span) return undefined;
  const indent = text.length - text.trimStart().length;
  const kept = Math.max(0, span[0] - indent) + (text.length - span[1]);
  return kept >= 2 && kept >= 0.3 * (text.length - indent) ? span : undefined;
}

const gutter = 'select-none px-2 text-end text-muted';
const codeCell = 'pe-4 whitespace-pre [[data-wrap=true]_&]:whitespace-pre-wrap [[data-wrap=true]_&]:[overflow-wrap:anywhere]';

function UnifiedRow({ line, pairs, width, htmlOf }: { line: DiffLine; pairs: Map<DiffLine, DiffLine>; width: string; htmlOf: HtmlOf }) {
  if (line.kind === 'hunk') return <div className={`${ROW_BG.hunk} px-3 py-0.5`}>{visibleText(line.text)}</div>;
  return (
    <div className={`grid ${ROW_BG[line.kind]}`} style={{ gridTemplateColumns: `${width} ${width} 1.5rem minmax(0,1fr)` }}>
      <span className={`${gutter} ${ROW_BAR[line.kind]}`}>{line.oldNo ?? ''}</span>
      <span className={gutter}>{line.newNo ?? ''}</span>
      <span className={`select-none text-center ${line.kind === 'add' ? 'text-finished' : line.kind === 'del' ? 'text-removed' : 'text-muted'}`} aria-hidden>{line.kind === 'add' ? '+' : line.kind === 'del' ? '−' : ''}</span>
      <span className={codeCell}><Code line={line} pairs={pairs} htmlOf={htmlOf} /></span>
    </div>
  );
}

function SplitRowView({ row, pairs, width, htmlOf }: { row: ReturnType<typeof splitRows>[number]; pairs: Map<DiffLine, DiffLine>; width: string; htmlOf: HtmlOf }) {
  if (row.hunk) return <div className={`${ROW_BG.hunk} px-3 py-0.5`}>{visibleText(row.hunk.text)}</div>;
  const side = (l: DiffLine | undefined, no: number | undefined) => (
    <>
      <span className={`${gutter} ${l ? `${ROW_BG[l.kind]} ${ROW_BAR[l.kind]}` : 'bg-surface-1'}`}>{no ?? ''}</span>
      <span className={`${codeCell} border-line ${l ? ROW_BG[l.kind] : 'bg-surface-1'}`}>
        {l && (l.kind === 'add' || l.kind === 'del') && <span className={`me-2 select-none ${l.kind === 'add' ? 'text-finished' : 'text-removed'}`} aria-hidden>{l.kind === 'add' ? '+' : '−'}</span>}
        {l ? <Code line={l} pairs={pairs} htmlOf={htmlOf} /> : ''}
      </span>
    </>
  );
  return (
    <div className="grid" style={{ gridTemplateColumns: `${width} minmax(0,1fr) ${width} minmax(0,1fr)` }}>
      {side(row.left, row.left?.oldNo)}
      {side(row.right, row.right?.newNo)}
    </div>
  );
}
