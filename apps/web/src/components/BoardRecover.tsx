import { Fragment, createContext, useContext, useEffect, useRef, useState } from 'react';
import type { BoardModel } from '../net/view';
import { t } from '../i18n';
import { downloadName, recoverErrorKey, type BoardNoticeApi, type BoardRecoverApi, type ResetDone, type SavedCopy } from '../net/boardRecover';
import { visible } from '../net/hidden';
import { Button, Callout, ConfirmDialog } from './kit';

/** ADR-0039 Amendment E: given only to the window of the owner of the whole hub, while the hub offers `board.recover.v1`. */
export const BoardRecoverContext = createContext<BoardRecoverApi | undefined>(undefined);

/**
 * Whether the Board panel asks about recovery: every board the hub keeps (no node writes it), not only one the window takes for shared.
 * The window's `shared` is a guess from machines online and tasks seen, and a refused board has no tasks to see, so with one of its
 * machines offline it would read as not shared and its owner would never be told (agent-193's review). STATUS is the owner's, read only
 * and cheap; for a board that reads it answers `board.recover_not_needed` and nothing shows.
 */
export const asksRecovery = (board: Pick<BoardModel, 'writer'>): boolean => !board.writer;

// The project can change without closing the Board. Drop the previous notice and any saved download immediately.
export function BoardRecovery({ board }: { board: BoardModel }) {
  if (!asksRecovery(board)) return null;
  return <Fragment key={board.projectId}>
    <BoardRecoverNotice projectId={board.projectId} project={board.project} />
    <BoardUnreadableNotice projectId={board.projectId} />
  </Fragment>;
}

type Said = { key: string; tone: 'danger' | 'success'; count?: number };

/** Saves the verified record on this device (the file manager's way: a link to the bytes, clicked once). */
function save(bytes: Uint8Array, name: string) {
  const url = URL.createObjectURL(new Blob([bytes as BlobPart], { type: 'application/octet-stream' }));
  const a = document.createElement('a');
  a.href = url; a.download = name; a.click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

/**
 * The notice of a shared board the hub keeps but cannot read (point 6). The owner's window asks once when the panel opens; nothing shows
 * for a board that reads. "Start a new board…" waits for a download checked in this panel, and sends that download's hash, so a record the
 * owner did not save is never set aside.
 */
export function BoardRecoverNotice({ projectId, project }: { projectId: string; project: string }) {
  const api = useContext(BoardRecoverContext);
  const [saved, setSaved] = useState<SavedCopy>();
  const [downloaded, setDownloaded] = useState<string>();
  const [busy, setBusy] = useState<'download' | 'reset'>();
  const [confirming, setConfirming] = useState(false);
  const opener = useRef<HTMLButtonElement>(null);
  const notice = useRef<HTMLDivElement>(null);
  const [said, setSaid] = useState<Said>();
  const [asked, setAsked] = useState(0);
  const gen = useRef(0);
  const downloading = useRef(false);
  // One RESET at a time, whatever the order in which React delivers the clicks (agent-193's review, N1).
  const resetting = useRef(false);
  useEffect(() => {
    if (!api) return;
    const at = ++gen.current;
    downloading.current = false;
    resetting.current = false;
    setSaved(undefined); setDownloaded(undefined); setBusy(undefined); setConfirming(false);
    // A refusal (not the owner after all, a lost link) shows nothing: the notice is only for an answer with a record.
    api.status(projectId).then(s => { if (gen.current === at) setSaved(s); }, () => {});
  }, [api, projectId, asked]);
  useEffect(() => () => { gen.current++; downloading.current = false; resetting.current = false; }, []);
  if (!api) return null;
  // Ask again from the start: the record changed under this window (another window reset it, or it was replaced).
  const again = (key: string) => { setSaid({ key, tone: 'danger' }); setAsked(n => n + 1); };
  const download = async () => {
    if (!saved || busy || downloading.current || resetting.current) return;
    downloading.current = true;
    const at = gen.current;
    setBusy('download'); setSaid(undefined);
    try {
      const got = await api.download(projectId);
      if (gen.current !== at) return;
      if (got.kind === 'done') {
        save(got.bytes, downloadName(projectId, got.sha256));
        if (got.sha256 !== saved.sha256) return again('board-recover-changed');
        setDownloaded(got.sha256);
        setSaid({ key: 'board-recover-downloaded', tone: 'success' });
      } else if (got.fault === 'changed') {
        return again('board-recover-changed');
      } else {
        setSaid({ key: 'board-recover-broken', tone: 'danger' });
      }
    } catch (e) {
      if (gen.current === at) setSaid({ key: recoverErrorKey(e), tone: 'danger' });
    } finally {
      if (gen.current === at) {
        downloading.current = false;
        setBusy(undefined);
      }
    }
  };
  const reset = async () => {
    setConfirming(false);
    if (!downloaded || busy || resetting.current) return;
    resetting.current = true;
    const at = gen.current;
    setBusy('reset'); setSaid(undefined);
    try {
      // It answers once a standby holds the change, so this can take a moment; the button stays busy and is not sent twice.
      const done: ResetDone = await api.reset(projectId, downloaded);
      if (gen.current !== at) return;
      setSaved(undefined); setDownloaded(undefined);
      setSaid({ key: 'board-recover-started', tone: 'success', count: done.keptCopies });
    } catch (e) {
      if (gen.current !== at) return;
      const key = recoverErrorKey(e);
      if (key === 'board-recover-mismatch' || key === 'board-recover-not-needed') return again(key);
      setSaid({ key, tone: 'danger' });
    } finally {
      resetting.current = false;
      if (gen.current === at) setBusy(undefined);
    }
  };
  const message = said && <p role={said.tone === 'danger' ? 'alert' : 'status'} data-recover-said={said.key}
    className={`m-0 text-caption ${said.tone === 'danger' ? 'text-danger' : 'text-muted'}`}>{t(said.key, said.count === undefined ? undefined : { count: said.count })}</p>;
  if (!saved) return said?.key === 'board-recover-started'
    ? <div ref={notice} tabIndex={-1} className="px-3 pt-3" data-board-recover=""><Callout tone="success" icon="check" title={t('board-recover-started', { count: said.count ?? 0 })} /></div>
    : null;
  return <div ref={notice} tabIndex={-1} className="px-3 pt-3" data-board-recover="">
    {/* The buttons sit under the words, wrapping, so a narrow Board panel (a phone) keeps the words readable: the kit's actions column
        would take the width two buttons need and leave none for them. */}
    <Callout tone="danger" icon="warn" title={t('board-recover-title')}>
      <p className="m-0">{t('board-recover-line')}</p>
      {!downloaded && <p className="m-0 text-caption text-muted">{t('board-recover-start-first')}</p>}
      {message}
      <div className="flex flex-wrap gap-2 pt-1">
        <Button size="sm" variant={downloaded ? 'secondary' : 'primary'} disabled={!!busy} aria-busy={busy === 'download' || undefined} onClick={download}>
          {t(busy === 'download' ? 'board-recover-downloading' : 'board-recover-download')}
        </Button>
        <Button ref={opener} size="sm" variant="danger-ghost" disabled={!downloaded || !!busy} aria-busy={busy === 'reset' || undefined}
          title={downloaded ? undefined : t('board-recover-start-first')} onClick={() => setConfirming(true)}>
          {t(busy === 'reset' ? 'board-recover-starting' : 'board-recover-start')}
        </Button>
      </div>
    </Callout>
    <ConfirmDialog open={confirming} icon="board" title={t('board-recover-confirm-title', { project: visible(project) })}
      body={t('board-recover-confirm-body')} cancel={t('board-recover-cancel')} confirm={t('board-recover-confirm')}
      returnFocus={() => opener.current} fallbackFocus={() => notice.current}
      onCancel={() => setConfirming(false)} onConfirm={reset} />
  </div>;
}

/** ADR-0039 Amendment F: given to the window of a member, a viewer or a scoped owner, while the hub offers `board.recover.notice.v1`. */
export const BoardNoticeContext = createContext<BoardNoticeApi | undefined>(undefined);

/**
 * The notice a person sees when a shared board of their project could not be read: the sentence and that the owner can recover it, with no
 * buttons (recovery is the owner's). Asked once when the panel opens; nothing shows for a board that reads, an older hub or no answer.
 */
export function BoardUnreadableNotice({ projectId }: { projectId: string }) {
  const api = useContext(BoardNoticeContext);
  const [unreadable, setUnreadable] = useState(false);
  useEffect(() => {
    setUnreadable(false);
    if (!api) return;
    let live = true;
    api.unreadable(projectId).then(u => { if (live) setUnreadable(u); }, () => {});
    return () => { live = false; };
  }, [api, projectId]);
  if (!api || !unreadable) return null;
  return <div className="px-3 pt-3" data-board-unreadable="">
    <Callout tone="danger" icon="warn" title={t('board-recover-title')}>
      <p className="m-0">{t('board-notice-line')}</p>
    </Callout>
  </div>;
}
