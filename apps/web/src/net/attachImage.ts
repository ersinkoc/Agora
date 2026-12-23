// Images to agents (ADR-0199, docs/ux/image-paste.md, t-11708): what the window checks, shrinks and cuts before it uploads an image to an
// agent's node. Loaded lazily, on the first image a person pastes, drops or picks: nothing here is in the window's entry.
// The node decides (type by leading bytes, 8 MiB an image, 6 a message, 32 MiB an agent); the window refuses early in the same words.
import type { agora } from '../gen/agora.js';
import type { CommandBody } from './live';
import { quotePath } from './desktopDrop';
import { imagePixels, stripImageMeta } from './imageMeta';

/** The four image types the node takes, by their leading bytes (never by the declared type or the name; never SVG). */
export type ImageType = 'image/png' | 'image/jpeg' | 'image/gif' | 'image/webp';

export const ATTACH_MAX_BYTES = 8 * 1024 * 1024;
/** The largest file the window reads at all, to shrink it under ATTACH_MAX_BYTES (a large PNG may shrink that far; a video never). */
export const ATTACH_READ_MAX_BYTES = 64 * 1024 * 1024;
/** The most pixels the window decodes (a small PNG may say 30000 × 30000 and freeze the tab). A PNG's, a JPEG's and a WebP's size is read
 *  from its header first (imageMeta.ts); a GIF is never decoded. */
export const ATTACH_MAX_PIXELS = 100_000_000;
/** How much of a file is read to find its pixel size: a JPEG's frame header may follow large EXIF, XMP and ICC segments (64 KiB each). */
export const ATTACH_HEAD_BYTES = 1024 * 1024;

/** A PNG's width × height from its IHDR (bytes 16–23, big-endian), or 0 when the head is too short to say. */
export function pngPixels(head: Uint8Array): number {
  if (head.length < 24) return 0;
  const v = new DataView(head.buffer, head.byteOffset, head.byteLength);
  return v.getUint32(16) * v.getUint32(20);
}
export const ATTACH_MAX_PER_MESSAGE = 6;
/** One chunk of an upload: each fits a frame (frames are at most 1 MiB). */
export const ATTACH_CHUNK_BYTES = 512 * 1024;
/** A screenshot's longest side after shrinking; most pastes are far under the node's bound then. */
export const ATTACH_LONGEST_SIDE = 2048;

const starts = (b: Uint8Array, sig: readonly number[], at = 0) => b.length >= at + sig.length && sig.every((x, i) => b[at + i] === x);

/** The image type of a file's first bytes (12 are enough), or undefined for anything else. */
export function sniffImage(head: Uint8Array): ImageType | undefined {
  if (starts(head, [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a])) return 'image/png';
  if (starts(head, [0xff, 0xd8, 0xff])) return 'image/jpeg';
  if (starts(head, [0x47, 0x49, 0x46, 0x38]) && (head[4] === 0x37 || head[4] === 0x39) && head[5] === 0x61) return 'image/gif';
  if (starts(head, [0x52, 0x49, 0x46, 0x46]) && starts(head, [0x57, 0x45, 0x42, 0x50], 8)) return 'image/webp';
  return undefined;
}

/** The size to redraw an image at so its longest side is `max`, or undefined when it already fits. */
export function fitLongestSide(width: number, height: number, max = ATTACH_LONGEST_SIDE): { width: number; height: number } | undefined {
  const longest = Math.max(width, height);
  if (!(longest > max) || width <= 0 || height <= 0) return undefined;
  const scale = max / longest;
  return { width: Math.max(1, Math.round(width * scale)), height: Math.max(1, Math.round(height * scale)) };
}

/** An upload's chunks, in order: views of `bytes`, each at most `size` long (one empty chunk for an empty file). */
export function chunksOf(bytes: Uint8Array, size = ATTACH_CHUNK_BYTES): Uint8Array[] {
  if (bytes.length === 0) return [bytes];
  const out: Uint8Array[] = [];
  for (let at = 0; at < bytes.length; at += size) out.push(bytes.subarray(at, Math.min(bytes.length, at + size)));
  return out;
}

/** An upload's id: 16 random bytes, the retry key (a retried chunk with the same id writes one file on the node). */
export function attachmentId(): Uint8Array {
  return crypto.getRandomValues(new Uint8Array(16));
}

/** Why an image cannot go, as the node says it (its stable codes) or as the window finds before uploading. */
export type AttachRefusal = 'type' | 'too-large' | 'too-many' | 'uploads-busy' | 'files-full' | 'agent-full' | 'other';

/** The node's stable error code (and its `limit` parameter) as a refusal. */
export function refusalOf(code: string, limit?: string | number): AttachRefusal {
  if (code === 'attach.type_unsupported') return 'type';
  // agora-node/src/attachments.rs reports UPLOADS (16), FILES (64) or PER_MESSAGE (6).
  if (code === 'attach.too_many') {
    if (Number(limit) === 16) return 'uploads-busy';
    if (Number(limit) === 64) return 'files-full';
    return 'too-many';
  }
  if (code === 'attach.too_large') return Number(limit) === 32 ? 'agent-full' : 'too-large';
  return 'other';
}

/** The locale key of a refusal's words (locales/<lang>/web.ftl, image-*). */
export const REFUSAL_KEY: Record<AttachRefusal, string> = {
  type: 'image-refused-type',
  'too-large': 'image-refused-too-large',
  'too-many': 'image-refused-too-many',
  'uploads-busy': 'image-refused-uploads-busy',
  'files-full': 'image-refused-files-full',
  'agent-full': 'image-refused-agent-full',
  other: 'image-refused-other',
};

/**
 * A pasted, dropped or picked image, ready to upload: shrunk to a longest side of 2048 px when it is larger (keeping its type; a GIF is
 * never redrawn, it may be animated), else as it is; either way without its metadata (EXIF, XMP, IPTC, comments, thumbnails: where and
 * when a photo was taken), keeping only the orientation a photo needs to show upright (imageMeta.ts). One whose metadata cannot be read
 * is redrawn, which keeps none; one that cannot be redrawn either is refused.
 */
export async function prepareImage(file: Blob): Promise<{ bytes: Uint8Array; type: ImageType } | { refused: AttachRefusal }> {
  // Refused before the whole file is read (agent-249): a file that is no image by its first bytes, one far too big to shrink under the
  // bound, and an image with more pixels than a tab can decode safely. A 4 GB video dropped on a pane is never read into memory.
  const head = new Uint8Array(await file.slice(0, Math.min(file.size, ATTACH_HEAD_BYTES)).arrayBuffer());
  const type = sniffImage(head.subarray(0, 12));
  if (!type) return { refused: 'type' };
  if (file.size > ATTACH_READ_MAX_BYTES) return { refused: 'too-large' };
  let pixels = type === 'image/gif' ? 0 : imagePixels(head, type);
  if (pixels !== undefined && pixels > ATTACH_MAX_PIXELS) return { refused: 'too-large' };
  const original = new Uint8Array(await file.arrayBuffer());
  // A JPEG's frame header may lie past the head (many large segments before it): the whole file, at most ATTACH_READ_MAX_BYTES, says it.
  // A JPEG or WebP that still does not say its size is not decoded (a PNG's always says it, in its first 24 bytes).
  if (pixels === undefined && file.size > head.length) pixels = imagePixels(original, type as 'image/jpeg' | 'image/webp');
  if (pixels === undefined ? type !== 'image/png' : pixels > ATTACH_MAX_PIXELS) return { refused: pixels === undefined ? 'other' : 'too-large' };
  if (type === 'image/gif') return original.length > ATTACH_MAX_BYTES ? { refused: 'too-large' } : { bytes: original, type };
  let bytes: Uint8Array | undefined = stripImageMeta(original, type);
  if (typeof createImageBitmap === 'function') {
    const bitmap = await createImageBitmap(file).catch(() => undefined);
    // Redrawn when it is larger than the bound, or when its metadata could not be read (a canvas writes none).
    const fit = bitmap && (fitLongestSide(bitmap.width, bitmap.height) ?? (bytes ? undefined : { width: bitmap.width, height: bitmap.height }));
    if (bitmap && fit) {
      const canvas = document.createElement('canvas');
      canvas.width = fit.width;
      canvas.height = fit.height;
      canvas.getContext('2d')?.drawImage(bitmap, 0, 0, fit.width, fit.height);
      const blob = await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, type, type === 'image/jpeg' ? 0.9 : undefined));
      // A browser that cannot write the type (WebP in an old Safari) gives PNG or nothing: then the original goes, unshrunk, without its
      // metadata. What a canvas wrote is cleaned too, in case a browser adds any.
      if (blob && sniffImage(new Uint8Array(await blob.slice(0, 12).arrayBuffer())) === type) {
        bytes = stripImageMeta(new Uint8Array(await blob.arrayBuffer()), type) ?? bytes;
      }
    }
    bitmap?.close();
  }
  if (!bytes) return { refused: 'other' };
  if (bytes.length > ATTACH_MAX_BYTES) return { refused: 'too-large' };
  return { bytes, type };
}

/** Where an image goes: the agent's node, the agent there, and how to send one command to it (the window's `api.command`). */
export interface AttachTarget {
  node: string;
  agentId: string;
  send: (node: string, body: CommandBody) => Promise<agora.v1.CommandOk.$Properties>;
}

/** An upload's end: the file's path on the agent's machine (said only to this window), a refusal, or the machine wants the owner's OK. */
export type UploadResult = { path: string } | { refused: AttachRefusal } | { grant: true };

const codeOf = (e: unknown): string => (typeof e === 'object' && e !== null && typeof (e as { code?: unknown }).code === 'string' ? (e as { code: string }).code : '');
const limitOf = (e: unknown): string | undefined => (typeof e === 'object' && e !== null ? (e as { params?: Record<string, string> }).params?.limit : undefined);

/**
 * Sends an image to the agent's node in 512 KiB chunks, in order, under one id (`agent.attach`, ADR-0199 decision 1). A chunk that fails for
 * any reason but the node's own answer is sent once more with the same id and index (the node writes one file per id). The node's refusal
 * (`attach.*`) ends it in words; `approval.grant_required` ends it so the window can ask the owner and send the image again.
 */
export async function uploadImage(target: AttachTarget, bytes: Uint8Array, mime: ImageType, id: Uint8Array = attachmentId()): Promise<UploadResult> {
  const parts = chunksOf(bytes);
  for (let index = 0; index < parts.length; index++) {
    let ok: agora.v1.CommandOk.$Properties | undefined;
    for (let attempt = 0; ok === undefined; attempt++) {
      try {
        ok = await target.send(target.node, {
          agentAttach: { agentId: target.agentId, attachmentId: id, mime, index, total: parts.length, size: bytes.length, data: parts[index] },
        });
      } catch (e) {
        const code = codeOf(e);
        if (code === 'approval.grant_required') return { grant: true };
        if (code.startsWith('attach.')) return { refused: refusalOf(code, limitOf(e)) };
        if (attempt >= 1) return { refused: 'other' };
      }
    }
    if (index === parts.length - 1) {
      const r = ok.agentAttach;
      return r?.complete && r.path ? { path: r.path } : { refused: 'other' };
    }
  }
  return { refused: 'other' };
}

/** The text typed into the pane for an uploaded image: its path quoted for any shell of the agent's machine (file-drop "Quoting, as
 *  built"), after the kind's prefix, then a space and never Enter. Undefined when the path cannot be typed safely. */
export function imagePathText(path: string, windows: boolean, prefix = ''): string | undefined {
  const quoted = quotePath(path, windows);
  return quoted === undefined ? undefined : `${prefix}${quoted} `;
}
