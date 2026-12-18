import { useEffect, useRef, useState, type ReactNode } from 'react';
import { t } from '../i18n';
import { visible } from '../net/hidden';
import { Icon } from './Icon';
import { ConfirmDialog } from './kit';
import type { DialogFocusTarget } from './kit/dialogFocus';

/** ADR-0157 Amendment B: the owner's Forget for a known folder; the hub's answer is undefined when it forgot it, else its code. */
export type ForgetFolder = (node: string, path: string) => Promise<string | undefined>;

/**
 * ADR-0157 Amendment B: Forget on the known-folder rows of Start an agent and Add a project. The × at a row's end forgets a folder
 * marked Not found at once, any other after the person's yes; a forgotten folder leaves the list at once, before the hub's event
 * arrives. Without `forgetFolder` (a member's or viewer's window) there is no ×. A button, not a ⋯ menu: the rows sit in a modal
 * dialog, where a menu list (in a portal outside it) gets no pointer and its Escape would close the dialog; no tooltip, which the
 * dialog's scrolling column would cut (its name, "Forget <folder>", is the button's accessible name, as the dialog's own × has).
 */
export function useKnownFolderForget(forgetFolder: ForgetFolder | undefined, fallbackFocus: DialogFocusTarget): {
  shown: (node: string, path: string) => boolean;
  button: (node: string, folder: { path: string; label: string }, gone: boolean, disabled: boolean) => ReactNode;
  error: ReactNode;
  dialog: ReactNode;
} {
  const opener = useRef<HTMLButtonElement>(null);
  const [asking, setAsking] = useState<{ node: string; path: string; label: string }>();
  const [forgotten, setForgotten] = useState<ReadonlySet<string>>(() => new Set());
  const [error, setError] = useState<string>();
  const [busy, setBusy] = useState(false);
  const busyRef = useRef(false);
  const genRef = useRef(0);
  const canForget = !!forgetFolder;
  useEffect(() => {
    genRef.current += 1;
    busyRef.current = false;
    setBusy(false);
    setAsking(undefined);
    setError(undefined);
    return () => { genRef.current += 1; busyRef.current = false; };
  }, [canForget]);
  const forget = async (node: string, path: string) => {
    if (!forgetFolder || busyRef.current) return;
    busyRef.current = true;
    const gen = genRef.current;
    setBusy(true);
    setAsking(undefined);
    setError(undefined);
    try {
      const code = await forgetFolder(node, path);
      if (genRef.current !== gen) return;
      if (code) setError(code === 'auth.forbidden' ? 'start-known-forget-forbidden' : 'start-known-forget-failed');
      else setForgotten((s) => new Set(s).add(`${node}\n${path}`));
    } catch {
      if (genRef.current === gen) setError('start-known-forget-failed');
    } finally {
      if (genRef.current === gen) {
        busyRef.current = false;
        setBusy(false);
      }
    }
  };
  return {
    shown: (node, path) => !forgotten.has(`${node}\n${path}`),
    button: (node, folder, gone, disabled) => forgetFolder &&
      <button type="button" className="ide-iconbtn size-7 flex-none" disabled={disabled || busy} aria-label={t('start-known-forget-name', { name: visible(folder.label) })}
        onClick={(event) => {
          if (gone) void forget(node, folder.path);
          else { opener.current = event.currentTarget; setAsking({ node, ...folder }); }
        }}>
        <Icon name="close" className="size-3.5" />
      </button>,
    error: error && <p role="alert" className="m-0 text-caption text-danger">{t(error)}</p>,
    dialog: <ConfirmDialog open={!!asking} icon="folder" title={t('start-known-forget-title', { name: visible(asking?.label ?? '') })}
      body={t('start-known-forget-body')} cancel={t('start-known-forget-keep')} confirm={t('start-known-forget-confirm')}
      returnFocus={() => opener.current} fallbackFocus={fallbackFocus}
      onCancel={() => setAsking(undefined)} onConfirm={() => { if (asking) void forget(asking.node, asking.path); }} />,
  };
}
