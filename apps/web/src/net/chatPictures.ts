// ADR-0199 Amendment C (docs/ux/image-paste.md section 5a): the pictures of a conversation that this window did not send itself, asked of
// the agent's machine. Only for a picture in view, one piece at a time for the whole window (the hub allows a connection one open read),
// and only in memory. A picture over one piece waits for a press, so that a phone does not load 8 MB unasked.
import type { agora } from '../gen/agora';
import type { ChatImageLine } from './chat';
import type { SentPicture } from './viewImage';

/** The capability of a machine that keeps the pictures of its conversations. */
export const CHAT_IMAGE_READ_CAPABILITY = 'chat.image_read.v1';
/** One piece, as the machine cuts them. */
export const PIECE_BYTES = 512 * 1024;
/** The largest picture that is asked for by itself, in view; a larger one waits for a press (ADR-0199 Amendment C, decision 6). */
const BY_ITSELF_BYTES = PIECE_BYTES;
/** The largest picture there is (ADR-0199). */
const MAX_BYTES = 8 * 1024 * 1024;
/** How many the window remembers, and what their large copies may come to. */
export const PICTURES_MAX = 60;
export const PICTURES_LARGE_BYTES = 24 * 1024 * 1024;
/** How many that did not come it remembers. */
export const PICTURES_MISSING_MAX = 200;

type Piece = agora.v1.AgentImageReadResult.$Properties;
/** One conversation's pictures: `key` is its agent (`node/agentId`), `read` asks for one piece, `away` while its machine is out of reach:
 *  then none is asked for by itself, and those in view are once it is back. */
export interface PictureSource { key: string; away?: boolean; read: (attachmentId: Uint8Array, index: number) => Promise<Piece> }
/** `gone`: the machine no longer keeps it. `failed`: it did not come this time; a press asks again. `button`: its box is a button
 *  already, and stays one, so that the keyboard stays on it. `left`: it went out of view, so it is asked for by itself when it is back. */
export type PictureState = { state: 'loading' | 'gone' | 'failed'; button?: boolean; left?: boolean } | { state: 'here'; picture: SentPicture };

interface Asked { key: string; source: PictureSource; image: ChatImageLine; pressed: boolean; button: boolean }
const held = new Map<string, PictureState>();
/** Who has a picture in view: the conversation and its History may show the same one. */
const viewers = new Map<string, Set<object>>();
let queue: Asked[] = [];
let running = false;
let era = 0;
let version = 0;
const listeners = new Set<() => void>();
export const picturesVersion = (): number => version;
export function subscribePictures(on: () => void): () => void {
  listeners.add(on);
  return () => { listeners.delete(on); };
}
function set(key: string, state: PictureState | undefined): void {
  held.delete(key);
  if (state) held.set(key, state);
  let large = 0;
  let count = 0;
  let missing = 0;
  for (const [k, v] of [...held].reverse()) {
    if (v.state === 'loading') continue;
    if (v.state !== 'here') { if (++missing > PICTURES_MISSING_MAX) held.delete(k); continue; }
    count += 1;
    if (count > PICTURES_MAX) { held.delete(k); continue; }
    if (!v.picture.large) continue;
    large += v.picture.large.bytes.length;
    if (large > PICTURES_LARGE_BYTES) held.set(k, { ...v, picture: { ...v.picture, large: undefined } });
  }
  version += 1;
  for (const on of listeners) on();
}

const keyOf = (source: PictureSource, image: ChatImageLine) => `${source.key}/${image.id}`;
export const pictureOf = (source: PictureSource | undefined, image: ChatImageLine): PictureState | undefined => (source ? held.get(keyOf(source, image)) : undefined);
/** Whether a picture is asked for by itself once it is in view. */
export const comesByItself = (image: ChatImageLine): boolean => image.size > 0 && image.size <= BY_ITSELF_BYTES;

const bytesOf = (hex: string) => Uint8Array.from({ length: hex.length / 2 }, (_, i) => parseInt(hex.slice(i * 2, i * 2 + 2), 16));
const codeOf = (e: unknown) => (typeof e === 'object' && e !== null ? (e as { code?: unknown }).code : undefined);

async function whole({ source, image }: Asked, still: () => boolean): Promise<Uint8Array | undefined> {
  const id = bytesOf(image.id);
  const parts: Uint8Array[] = [];
  let got = 0;
  // What the conversation said of it, and one size and one number of pieces from the first piece to the last.
  let size = image.size;
  for (let index = 0, total = 1; index < total; index++) {
    const piece = await source.read(id, index);
    if (!still()) return undefined;
    const says = Number(piece.size?.toString() ?? 0);
    if (size === 0) size = says;
    const data = piece.data ?? new Uint8Array();
    // What the machine says is held to the same bounds as a picture that is sent.
    if (piece.mime !== image.mime || says !== size || size < 1 || size > MAX_BYTES || piece.total !== Math.ceil(size / PIECE_BYTES)) return undefined;
    if (data.length !== Math.min(PIECE_BYTES, size - got)) return undefined;
    total = piece.total;
    got += data.length;
    parts.push(data);
  }
  const bytes = new Uint8Array(got);
  let at = 0;
  for (const p of parts) { bytes.set(p, at); at += p.length; }
  return bytes;
}

async function run(): Promise<void> {
  if (running) return;
  running = true;
  try {
    for (let next = queue.shift(); next; next = queue.shift()) {
      const { key, image } = next;
      const mine = era;
      const still = () => era === mine;
      const { button } = next;
      let state: PictureState = { state: 'failed', button: true };
      try {
        const bytes = await whole(next, still);
        const picture = bytes && still() ? await (await import('./viewImage')).sentPicture(bytes, image.mime) : undefined;
        if (picture) state = { state: 'here', picture };
      } catch (e) {
        if (codeOf(e) === 'attach.unknown') state = { state: 'gone', button };
      }
      if (still()) set(key, state.state === 'failed' && !next.pressed && !viewers.has(key) ? { ...state, left: true } : state);
    }
  } finally {
    running = false;
  }
}

/** Asks for a picture: `viewer` has it in view, until it says so to [`leavePicture`]. Without one the person pressed it, so it goes first,
 *  whatever its size, and one that failed is asked again. */
export function askPicture(source: PictureSource, image: ChatImageLine, viewer?: object): void {
  const key = keyOf(source, image);
  const pressed = !viewer;
  if (viewer) viewers.set(key, (viewers.get(key) ?? new Set()).add(viewer));
  const had = held.get(key);
  const now = had?.state;
  if (now === 'here' || now === 'gone') return;
  if (now === 'loading') {
    const waits = queue.findIndex((q) => q.key === key);
    if (pressed && waits >= 0) { queue.unshift(...queue.splice(waits, 1).map((q) => ({ ...q, pressed, button: true }))); set(key, { state: 'loading', button: true }); }
    return;
  }
  if (!pressed && ((now === 'failed' && !had?.left) || !comesByItself(image))) return;
  const button = pressed || now === 'failed';
  const asked = { key, source, image, pressed, button };
  if (pressed) queue.unshift(asked); else queue.push(asked);
  set(key, { state: 'loading', button });
  void run();
}

/** It went out of `viewer`'s view. Once nobody has it in view, one that still
 *  waits its turn is not asked for, and one that did not come is asked for again when it is back. */
export function leavePicture(source: PictureSource, image: ChatImageLine, viewer: object): void {
  const key = keyOf(source, image);
  const others = viewers.get(key);
  others?.delete(viewer);
  if (others?.size) return;
  viewers.delete(key);
  const had = held.get(key);
  const waited = queue.some((q) => q.key === key);
  if (had?.state !== 'failed' && !waited) return;
  if (waited) queue = queue.filter((q) => q.key !== key);
  // A large one waits for a press again; its box is a button without this.
  set(key, comesByItself(image) && had?.state !== 'here' && had?.button ? { state: 'failed', button: true, left: true } : undefined);
}

/** Forgets every picture: a new session, and tests. */
export function forgetPictures(): void {
  era += 1;
  queue = [];
  held.clear();
  viewers.clear();
  version += 1;
  for (const on of listeners) on();
}
