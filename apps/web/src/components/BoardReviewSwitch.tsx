// ADR-0125 Amendment C (t-6479): the owner turns a shared board's Review on or off, after a confirm that says what changes. Given only to
// the owner's window when its hub answers the switch (`task.review.set.v1`).
import * as Dialog from '@radix-ui/react-dialog';
import { createContext, useContext, useEffect, useRef, useState } from 'react';
import { t } from '../i18n';
import { CommandError } from '../net/live';
import { errorText } from '../net/errorText';
import { Icon } from './Icon';
import { Button } from './kit';
import { restoreDialogFocus, type DialogReturnFocus } from './kit/dialogFocus';

export interface BoardReviewSwitchApi {
  /** Turns the project's Review on or off; rejects with the hub's refusal. Left out while the link is not live. */
  set?: (projectId: string, enabled: boolean) => Promise<void>;
}
export const BoardReviewSwitchContext = createContext<BoardReviewSwitchApi | undefined>(undefined);

/** Says what turning Review on (`enabled`) or off changes, and asks; neither answer is destructive, so neither is red. */
export function ReviewConfirm({ enabled, open, onCancel, onConfirm, returnFocus, fallbackFocus }: {
  enabled: boolean; open: boolean; onCancel: () => void; onConfirm: () => void;
} & DialogReturnFocus) {
  return (
    <Dialog.Root open={open} onOpenChange={(o) => { if (!o) onCancel(); }}>
      <Dialog.Portal>
        <Dialog.Overlay className="kit-overlay" />
        <Dialog.Content className="kit-dialog" data-review-confirm={enabled ? 'on' : 'off'}
          onCloseAutoFocus={(event) => restoreDialogFocus(event, returnFocus, fallbackFocus)}>
          <span aria-hidden className="kit-chip kit-tone-accent"><Icon name="check" /></span>
          <Dialog.Title className="kit-dialog__title">{t(enabled ? 'board-review-on-title' : 'board-review-off-title')}</Dialog.Title>
          <Dialog.Description className="kit-dialog__body">{t(enabled ? 'board-review-on-body' : 'board-review-off-body')}</Dialog.Description>
          <div className="kit-dialog__actions">
            <Button onClick={onCancel}>{t('board-review-keep')}</Button>
            <Button variant="primary" data-review-confirm-go="" onClick={onConfirm}>{t(enabled ? 'board-review-turn-on' : 'board-review-turn-off')}</Button>
          </div>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

/** The words of a refused switch: the hub's code in words (a task still waiting names it), else a plain failure. */
export function reviewRefusal(e: unknown): string {
  return (e instanceof CommandError && errorText(e.code, e.params)) || t('board-review-failed');
}

/** The switch on a shared board's settings: whether reported tasks wait for the owner's decision, and a button to change it. */
export function BoardReviewSwitch({ projectId, enabled }: { projectId: string; enabled: boolean }) {
  const api = useContext(BoardReviewSwitchContext);
  const opener = useRef<HTMLButtonElement>(null);
  const setting = useRef<HTMLDivElement>(null);
  const [asking, setAsking] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string>();
  const gen = useRef(0);
  const busyRef = useRef(false);
  const canSet = !!api?.set;
  useEffect(() => {
    gen.current++;
    busyRef.current = false;
    setAsking(false);
    setBusy(false);
    setError(undefined);
    return () => { gen.current++; busyRef.current = false; };
  }, [projectId, canSet]);
  if (!api) return null;
  const go = () => {
    setAsking(false);
    if (!api.set || busyRef.current) return;
    busyRef.current = true;
    const mine = ++gen.current;
    setBusy(true); setError(undefined);
    api.set(projectId, !enabled).then(
      () => { if (gen.current === mine) { busyRef.current = false; setBusy(false); } },
      (e: unknown) => { if (gen.current === mine) { busyRef.current = false; setBusy(false); setError(reviewRefusal(e)); } },
    );
  };
  return (
    <div ref={setting} tabIndex={-1} className="grid min-w-0 gap-1 text-xs" data-board-review={enabled ? 'on' : 'off'}>
      <span className="text-muted">{t('board-review-label')}</span>
      <div className="flex min-w-0 flex-wrap items-center gap-2">
        <span className="min-w-0 flex-1">{t(enabled ? 'board-review-on-now' : 'board-review-off-now')}</span>
        <Button ref={opener} size="sm" disabled={!api.set || busy} data-board-review-switch="" onClick={() => setAsking(true)}>
          {t(enabled ? 'board-review-turn-off' : 'board-review-turn-on')}
        </Button>
      </div>
      {error && <p role="alert" className="m-0 text-caption text-danger">{error}</p>}
      <ReviewConfirm enabled={!enabled} open={asking} returnFocus={() => opener.current} fallbackFocus={() => setting.current} onCancel={() => setAsking(false)} onConfirm={go} />
    </div>
  );
}
