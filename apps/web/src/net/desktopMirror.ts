// ADR-0194: in the desktop app a preview is shown in the pane through a loopback mirror the app opens (`preview_mirror_open`): the app
// itself trades the entry ticket for the preview's credential, so the credential never reaches this page or the webview's cookies, and the
// frame goes to `http://127.0.0.1:<mirror>/`. The shell answers with a stable code (`refused`, `limit`, `port`, `ticket`, `entry`).
import { shellInvoke } from './desktopShell';

export type MirrorResult = { ok: true; port: number } | { ok: false; code: string };

const here = () => (typeof window !== 'undefined' ? window : undefined);

/** Asks the app for a mirror of the hub's preview port `port`, entered with `ticket`; its loopback port, or why not (an app older than the command too). */
export async function openMirror(port: number, ticket: string, w: unknown = here()): Promise<MirrorResult> {
  const invoke = shellInvoke(w);
  if (!invoke) return { ok: false, code: 'refused' };
  try {
    const mirror = await invoke('preview_mirror_open', { port, ticket });
    return typeof mirror === 'number' && Number.isInteger(mirror) && mirror > 0 && mirror < 65536 ? { ok: true, port: mirror } : { ok: false, code: 'failed' };
  } catch (e) {
    return { ok: false, code: typeof e === 'string' ? e : 'failed' };
  }
}

/** Ends the mirror on loopback `port`; nothing to say when it cannot. */
export async function closeMirror(port: number, w: unknown = here()): Promise<void> {
  try { await shellInvoke(w)?.('preview_mirror_close', { port }); } catch { /* the app ends it with its tunnel or its 8 hours */ }
}
