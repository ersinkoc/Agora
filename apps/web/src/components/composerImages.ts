// ADR-0199 step 2b (t-11708, docs/ux/image-paste.md section 5): the images a chat composer holds before they are sent, and sending them.
//
// Picked, pasted or dropped images are checked and shrunk at once (net/attachImage.ts, loaded only when the first image comes), and wait in
// the composer as thumbnails. Send uploads each one to the agent's machine (`agent.attach`), then sends the message naming them
// (`agentPrompt.attachmentIds`). The bytes stay until the message went: a message that was refused keeps its images, and sending again uses
// the ids already uploaded (the node takes an id back when the message did not reach the agent), or uploads once more when the node no
// longer knows them (`attach.unknown`: the agent restarted). A message is never sent without the images it was meant to carry.
import { useCallback, useLayoutEffect, useRef, useState } from 'react';
import type { AttachRefusal, AttachTarget, ImageType } from '../net/attachImage';
import type { PromptResult } from './chatActions';
import { addPicture, rememberSent, sentEra } from '../net/sentImages';

/** At most this many images go with one message (ADR-0199; the node's `PER_MESSAGE`). */
export const COMPOSER_MAX_IMAGES = 6;
/** A picture not read by then is left out for good: Send waits for no file the browser hangs on (t-17782). */
export const READ_LIMIT_MS = 30_000;
/** The thumbnail's side in CSS pixels; drawn at twice that for sharp screens. */
const THUMB_PX = 56;

export interface ComposerImage {
  key: number;
  /** The file's own name (the person's text, shown as the thumbnail's title), or empty for a pasted image. */
  name: string;
  bytes: Uint8Array;
  type: ImageType;
  /** A small `data:` picture of it, or undefined when the browser could not draw it (a name tile is shown). */
  thumb?: string;
  /** The id it was uploaded under, and to which agent (`node/agentId`), once uploaded. */
  sent?: { to: string; id: Uint8Array };
}

/** Why images were not added or not sent, in the image words of docs/ux/image-paste.md section 3, or that the owner's OK is needed first. */
export type ComposerImagesNote = AttachRefusal | 'grant';
const NOTE_KEY: Record<ComposerImagesNote, string> = {
  grant: 'image-grant-send-again',
  type: 'image-refused-type',
  'too-large': 'image-refused-too-large',
  'too-many': 'image-refused-too-many',
  'uploads-busy': 'image-refused-uploads-busy',
  'files-full': 'image-refused-files-full',
  'agent-full': 'image-refused-agent-full',
  other: 'image-refused-other',
};
export const composerNoteKey = (n: ComposerImagesNote): string => NOTE_KEY[n];

/** t-13750: a file the last add left out, and why. */
export interface LeftOut { readonly name: string; readonly reason: ComposerImagesNote }
const NONE: readonly LeftOut[] = [];
/** The note's words: one file left out says why, as before; several say how many, which (three names at most) and each reason once. */
export function composerNoteWords(note: ComposerImagesNote, leftOut: readonly LeftOut[], t: (id: string, args?: Record<string, string | number>) => string): string {
  if (leftOut.length < 2) return t(NOTE_KEY[note]);
  const named = leftOut.map((l) => l.name).filter(Boolean);
  const shown = named.slice(0, 3).join(', ');
  const names = named.length > 3 ? `${shown} ${t('image-left-out-more', { count: named.length - 3 })}` : shown;
  const reasons = [...new Set(leftOut.map((l) => NOTE_KEY[l.reason]))].map((key) => t(key));
  return [t(names ? 'image-left-out' : 'image-left-out-unnamed', { count: leftOut.length, names }), ...reasons].join(' ');
}

/** What sending ended in: the message's own result, or a note about its images (then nothing was sent). */
export type ShipResult = { result: boolean | PromptResult } | { note: ComposerImagesNote };

const load = () => import('../net/attachImage');

async function thumbOf(bytes: Uint8Array, type: ImageType): Promise<string | undefined> {
  if (typeof createImageBitmap !== 'function') return undefined;
  const bitmap = await createImageBitmap(new Blob([bytes as BlobPart], { type })).catch(() => undefined);
  if (!bitmap) return undefined;
  try {
    const side = THUMB_PX * 2;
    const canvas = document.createElement('canvas');
    canvas.width = side;
    canvas.height = side;
    const ctx = canvas.getContext('2d');
    if (!ctx) return undefined;
    // Cover: the middle square of the picture.
    const s = Math.min(bitmap.width, bitmap.height);
    ctx.drawImage(bitmap, (bitmap.width - s) / 2, (bitmap.height - s) / 2, s, s, 0, 0, side, side);
    return canvas.toDataURL('image/jpeg', 0.8);
  } catch {
    return undefined;
  } finally {
    bitmap.close();
  }
}

type Read = { bytes: Uint8Array; type: ImageType; thumb?: string } | { refused: AttachRefusal };
/** A file as the composer holds it, `code` being loaded for it within the same limit. One that cannot be read, or not in time, is refused; what comes of it later goes nowhere. */
async function readImage(code: ReturnType<typeof load>, file: Blob): Promise<Read> {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const read = async (): Promise<Read> => {
    const ready = await (await code).prepareImage(file);
    if ('refused' in ready) return ready;
    const thumb = await thumbOf(ready.bytes, ready.type);
    return { ...ready, ...(thumb ? { thumb } : {}) };
  };
  const late = new Promise<Read>((done) => { timer = setTimeout(() => done({ refused: 'other' }), READ_LIMIT_MS); });
  try {
    return await Promise.race([read(), late]);
  } catch {
    return { refused: 'other' };
  } finally {
    clearTimeout(timer);
  }
}

const targetKey = (t: AttachTarget) => `${t.node}/${t.agentId}`;
const codeOf = (r: boolean | PromptResult) => (typeof r === 'object' && !r.ok ? r.code : undefined);

/** The composer's images for one agent: they are dropped when the composer shows another agent. */
export function useComposerImages(agentKey: string) {
  const [images, setImages] = useState<readonly ComposerImage[]>([]);
  const [note, setNoteState] = useState<ComposerImagesNote | undefined>(undefined);
  const [leftOut, setLeftOut] = useState<readonly LeftOut[]>(NONE);
  // Any note but an add's own names no file.
  const setNote = useCallback((n: ComposerImagesNote | undefined) => { setNoteState(n); setLeftOut(NONE); }, []);
  const now = useRef(images);
  now.current = images;
  const seq = useRef(0);
  const gen = useRef(0);
  // t-17782: the files still being read for this agent, and what the adds that ran together left out.
  const pending = useRef(0);
  const [reading, setReading] = useState(false);
  const lost = useRef<readonly LeftOut[]>(NONE);
  const setPending = useCallback((n: number) => { pending.current = n; setReading(n > 0); }, []);
  // Another agent in the same composer: its images are not this one's. A layout effect, so it runs before the composer's own layout
  // effect that puts back what this agent held (t-11898), declared after this hook.
  const shown = useRef(agentKey);
  useLayoutEffect(() => {
    if (shown.current === agentKey) return;
    shown.current = agentKey;
    gen.current++;
    now.current = [];
    setImages([]);
    setPending(0);
    setNote(undefined);
  }, [agentKey, setNote, setPending]);

  /** t-11898: puts back the images this agent's composer held when it was last drawn in this connection. Keys go on from theirs, so one
   *  added after them never takes a key already shown. */
  const restore = useCallback((list: readonly ComposerImage[]) => {
    gen.current++;
    // t-17861: a message that did not go and what was written later can hold more together than one message takes: the first stay.
    const out = list.slice(COMPOSER_MAX_IMAGES);
    now.current = out.length ? list.slice(0, COMPOSER_MAX_IMAGES) : list;
    seq.current = Math.max(seq.current, ...list.map((i) => i.key));
    setImages(now.current);
    setPending(0);
    if (out.length) { setNote('too-many'); setLeftOut(out.map((i) => ({ name: i.name, reason: 'too-many' as const }))); }
  }, [setNote, setPending]);

  /** Checks and adds images, up to [`COMPOSER_MAX_IMAGES`] in all; a file refused says why and the others are still added. */
  /** `earlier`: files refused before they got here (a desktop drop's file the shell would not hand over), said as the others are. */
  const add = useCallback(async (files: readonly Blob[], earlier: readonly AttachRefusal[] = []) => {
    if (files.length === 0 && earlier.length === 0) return;
    const outs: LeftOut[] = earlier.map((reason) => ({ name: '', reason }));
    const nameOf = (file: Blob) => (file instanceof File ? file.name : '');
    if (pending.current === 0) lost.current = NONE;
    const say = () => { lost.current = [...lost.current, ...outs]; setNote(lost.current[0]?.reason); setLeftOut(lost.current); };
    if (files.length === 0) { say(); return; }
    const mine = gen.current;
    setPending(pending.current + files.length);
    const code = load();
    // A load that failed, or outlasted the first file's limit, refuses the files left at once: they do not each wait for it again.
    let loaded = false;
    code.then(() => { loaded = true; }, () => {});
    for (const [i, file] of files.entries()) {
      if (gen.current !== mine) return;
      const full = () => now.current.length >= COMPOSER_MAX_IMAGES;
      const ready: Read = full() ? { refused: 'too-many' } : i > 0 && !loaded ? { refused: 'other' } : await readImage(code, file);
      if (gen.current !== mine) return;
      if ('refused' in ready && ready.refused !== 'too-many') { outs.push({ name: nameOf(file), reason: ready.refused }); continue; }
      if ('refused' in ready || full()) { outs.push(...files.slice(i).map((f) => ({ name: nameOf(f), reason: 'too-many' as const }))); break; }
      const image: ComposerImage = { key: ++seq.current, name: file instanceof File ? file.name : '', bytes: ready.bytes, type: ready.type, ...(ready.thumb ? { thumb: ready.thumb } : {}) };
      now.current = [...now.current, image];
      setImages(now.current);
    }
    setPending(pending.current - files.length);
    say();
  }, [setNote, setPending]);
  /** Whether a file is still being read: Send is not ready then (t-17782). Also true before the next draw knows it. */
  const isReading = useCallback(() => pending.current > 0, []);

  const remove = useCallback((key: number) => {
    now.current = now.current.filter((i) => i.key !== key);
    setImages(now.current);
    setNote(undefined);
  }, []);

  /**
   * Uploads `list` to `target` (those not uploaded there yet) and sends the message with their ids through `prompt`. On success the sent
   * images leave the composer (one added meanwhile stays). A message the node refused because it no longer knows an id is sent once more
   * with the images uploaded again. Upload refusals and the owner's OK come back as a note, with nothing sent.
   */
  const ship = useCallback(async (target: AttachTarget, list: readonly ComposerImage[], prompt: (ids: readonly Uint8Array[]) => Promise<boolean | PromptResult>): Promise<ShipResult> => {
    const { uploadImage, attachmentId } = await load();
    const to = targetKey(target);
    const mine = gen.current;
    const era = sentEra();
    setNote(undefined);
    const upload = async (fresh: boolean): Promise<Uint8Array[] | ComposerImagesNote> => {
      const ids: Uint8Array[] = [];
      for (const image of list) {
        if (!fresh && image.sent?.to === to) { ids.push(image.sent.id); continue; }
        const id = attachmentId();
        const r = await uploadImage(target, image.bytes, image.type, id);
        if ('grant' in r) return 'grant';
        if ('refused' in r) return r.refused;
        image.sent = { to, id };
        // ADR-0199 Amendment A: the bubble of the message that carries it shows this thumbnail (net/sentImages.ts).
        rememberSent(id, { name: image.name, ...(image.thumb ? { thumb: image.thumb } : {}) }, era);
        // t-16000: its picture follows on its own, so drawing it never holds up the message.
        void import('../net/viewImage').then((m) => m.sentPicture(image.bytes, image.type)).then((picture) => { if (picture) addPicture(id, picture, era); }, () => {});
        ids.push(id);
      }
      return ids;
    };
    for (let attempt = 0; attempt < 2; attempt++) {
      const ids = await upload(attempt > 0);
      if (!Array.isArray(ids)) { if (gen.current === mine) setNote(ids); return { note: ids }; }
      const result = await prompt(ids);
      const code = codeOf(result);
      if (code === 'attach.unknown' && attempt === 0) continue;
      // The machine wants the owner's OK for the message: the question opens on its own and does not send it (net/useGrantFlow.ts), so
      // the composer keeps it and says to send it again.
      if (code === 'approval.grant_required') { if (gen.current === mine) setNote('grant'); return { note: 'grant' }; }
      if (code?.startsWith('attach.')) {
        const { refusalOf } = await load();
        const refused = refusalOf(code);
        if (gen.current === mine) setNote(refused);
        return { note: refused };
      }
      if ((typeof result === 'boolean' ? result : result.ok) && gen.current === mine) {
        const gone = new Set(list.map((i) => i.key));
        now.current = now.current.filter((i) => !gone.has(i.key));
        setImages(now.current);
      }
      return { result };
    }
    if (gen.current === mine) setNote('other');
    return { note: 'other' };
  }, []);

  return { images, note, leftOut, reading, isReading, add, remove, ship, restore, clearNote: useCallback(() => setNote(undefined), [setNote]) };
}
