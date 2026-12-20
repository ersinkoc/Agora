// ADR-0199 option A in a terminal pane (docs/ux/image-paste.md section 4, t-11708): an image pasted or dropped on an agent's pane is sent to
// the agent's machine, and the file's path there is typed at the cursor through the pane's own paste (its guard and the typing gate), quoted,
// with a space and never Enter. The pane's note line says what happened. The upload code loads on the first image.
import { useCallback, useEffect, useRef, useState, type RefObject } from 'react';
import { t } from '../i18n';
import type { TerminalRenderer } from './renderer';
import type { PaneImages, PaneImagesOff } from './paneImages';
import type { AttachRefusal } from '../net/attachImage';

/** How long "Image sent to laptop" (and a refusal) stays in the note line. */
export const IMAGE_NOTE_MS = 4000;
/** How long a held image waits for the owner's OK before it is let go. */
export const IMAGE_GRANT_WAIT_MS = 120_000;
/** Most images one paste or drop sends (ADR-0199: 6 a message). */
export const IMAGES_AT_ONCE = 6;

type Upload = typeof import('../net/attachImage');
let upload: Promise<Upload> | undefined;
const loadUpload = (): Promise<Upload> => (upload ??= import('../net/attachImage'));

/** Which pane's agent a lookup answers for: equal for two answers about the same agent on the same machine. */
const imagesKey = (images: PaneImages | PaneImagesOff | undefined): string | undefined =>
  typeof images === 'object' ? `${images.node}/${images.agentId}` : images;

/** What a pane takes when it takes images: `note` for its note line, `take` for a paste or a drop of files. */
export function useImagePaste(images: PaneImages | PaneImagesOff | undefined, renderer: RefObject<TerminalRenderer | undefined>) {
  const [note, setNote] = useState<string | undefined>(undefined);
  const timer = useRef<number | undefined>(undefined);
  const busy = useRef(false);
  const current = useRef(images);
  current.current = images;
  useEffect(() => () => window.clearTimeout(timer.current), []);

  const say = useCallback((text: string | undefined, stay = false) => {
    window.clearTimeout(timer.current);
    setNote(text);
    if (text && !stay) timer.current = window.setTimeout(() => setNote(undefined), IMAGE_NOTE_MS);
  }, []);

  // `refused`: files of a desktop drop the shell would not hand over (not an image, too big), said once the others have gone.
  // The window hands a pane a new PaneImages object on every render, so "is this still the same pane's agent" compares a key (agent-249).
  const take = useCallback((files: readonly File[], refused: readonly AttachRefusal[] = []) => {
    const target = current.current;
    if (!target || files.length + refused.length === 0) return;
    if (target === 'machine' || target === 'kind') { say(t(target === 'machine' ? 'image-off-machine' : 'image-off-kind')); return; }
    if (busy.current) return;
    busy.current = true;
    const key = imagesKey(target);
    const same = () => imagesKey(current.current) === key;
    void (async () => {
      try {
        const m = await loadUpload();
        // More than six: the first six go, and the note says the limit once they have.
        let refusal: string | undefined = files.length > IMAGES_AT_ONCE ? m.REFUSAL_KEY['too-many'] : refused[0] ? m.REFUSAL_KEY[refused[0]] : undefined;
        let sent = 0;
        for (const file of files.slice(0, IMAGES_AT_ONCE)) {
          if (!same()) { say(undefined); return; }
          say(t('image-sending'), true);
          const ready = await m.prepareImage(file);
          if ('refused' in ready) { refusal = m.REFUSAL_KEY[ready.refused]; continue; }
          let r = await m.uploadImage(target, ready.bytes, ready.type);
          // The machine wants the owner's OK to type into this agent (ADR-0041): the window asks it (the grant question opens on its own);
          // the image waits for it, within one 2-minute bound, and goes once it is given. A change of grants that gives none (another
          // agent's, an end) leaves it waiting inside the same bound.
          const until = Date.now() + IMAGE_GRANT_WAIT_MS;
          while ('grant' in r) {
            say(t('image-needs-ok'), true);
            const granted = await new Promise<boolean>((resolve) => {
              const off = target.onGranted(() => { off(); window.clearTimeout(wait); resolve(true); });
              const wait = window.setTimeout(() => { off(); resolve(false); }, Math.max(0, until - Date.now()));
            });
            if (!same()) { say(undefined); return; }
            if (!granted) { say(t('image-needs-ok')); return; }
            say(t('image-sending'), true);
            r = await m.uploadImage(target, ready.bytes, ready.type);
          }
          if ('refused' in r) { refusal = m.REFUSAL_KEY[r.refused]; continue; }
          const text = m.imagePathText(r.path, target.windows, target.prefix);
          const pane = renderer.current;
          if (!text || !pane || !same()) { refusal = m.REFUSAL_KEY.other; continue; }
          pane.paste(text);
          pane.focus();
          sent++;
        }
        say(refusal ? t(refusal) : sent > 0 ? t('image-sent', { machine: target.machine, count: sent }) : undefined);
      } catch {
        say(t('image-refused-other'));
      } finally {
        busy.current = false;
      }
    })();
  }, [say, renderer]);

  return { note, take, on: images !== undefined };
}

/** The image files among a drop's items (any file: the type is decided by its bytes, never its name or declared type). */
export function droppedFiles(dt: DataTransfer | null): File[] {
  if (!dt) return [];
  return Array.from(dt.files ?? []);
}
