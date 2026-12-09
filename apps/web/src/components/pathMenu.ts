// A file's or a changed file's right-click menu (t-3729), in Files and in Changes: Open (or Open diff), Reveal in Files, Copy path. Each is
// also the row's own click or the file view's own buttons; Copy path copies the path as the row shows it, relative to the workspace.
import { writeClipboardText } from '../net/clipboard';
import { t } from '../i18n';
import { contextMenu } from '../layout/ContextMenu';
import type { MenuItem } from '../layout/Menu';
import { visible } from '../net/hidden';

export interface PathActions {
  open?: () => void;
  openLabel?: 'files-menu-open' | 'files-menu-open-diff' | 'files-menu-open-folder';
  reveal?: () => void;
}

export function pathMenuItems(path: string, a: PathActions): MenuItem[] {
  return [
    ...(a.open ? [{ label: t(a.openLabel ?? 'files-menu-open'), run: a.open }] : []),
    ...(a.reveal ? [{ label: t('files-menu-reveal'), run: a.reveal }] : []),
    { label: t('files-menu-copy-path'), divider: !!(a.open || a.reveal), run: () => { void writeClipboardText(path).catch(() => undefined); } },
  ];
}

/** The handlers that give a row for `path` its right-click menu. */
export const pathMenu = (path: string, a: PathActions) => contextMenu(t('files-menu', { path: visible(path) }), () => pathMenuItems(path, a));
