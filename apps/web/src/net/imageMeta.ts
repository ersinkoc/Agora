// What an image says besides its pixels (t-11708 follow-ups, agent-249's N2 and N4): a photo's EXIF holds where and when it was taken and
// on what camera, and often a thumbnail of the uncropped picture; XMP, IPTC and comments hold more. None of it goes to an agent: the window
// removes it from the bytes, without decoding or redrawing the pixels, and keeps only the orientation a photo needs to show upright. It
// also reads a JPEG's and a WebP's pixel size from its header, as a PNG's, so a huge one is refused before the browser decodes it.
// Pure byte work, no I/O; loaded with attachImage.ts.

type Kind = 'image/png' | 'image/jpeg' | 'image/webp';

const u16be = (b: Uint8Array, at: number) => (b[at]! << 8) | b[at + 1]!;
const u32be = (b: Uint8Array, at: number) => ((b[at]! << 24) >>> 0) + (b[at + 1]! << 16) + (b[at + 2]! << 8) + b[at + 3]!;
const u16le = (b: Uint8Array, at: number) => b[at]! | (b[at + 1]! << 8);
const u24le = (b: Uint8Array, at: number) => b[at]! | (b[at + 1]! << 8) | (b[at + 2]! << 16);
const u32le = (b: Uint8Array, at: number) => (b[at]! | (b[at + 1]! << 8) | (b[at + 2]! << 16)) + b[at + 3]! * 0x1000000;
const ascii = (b: Uint8Array, at: number, text: string) => at + text.length <= b.length && [...text].every((c, i) => b[at + i] === c.charCodeAt(0));

function join(parts: readonly Uint8Array[]): Uint8Array {
  const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
  let at = 0;
  for (const p of parts) { out.set(p, at); at += p.length; }
  return out;
}

// ---- Orientation: the one EXIF field that is kept ----

/** The orientation (1–8) in a TIFF block (EXIF's body), or undefined when it says none or cannot be read. */
export function tiffOrientation(t: Uint8Array): number | undefined {
  if (t.length < 8) return undefined;
  const le = t[0] === 0x49 && t[1] === 0x49;
  if (!le && !(t[0] === 0x4d && t[1] === 0x4d)) return undefined;
  const r16 = (at: number) => (le ? u16le(t, at) : u16be(t, at));
  const r32 = (at: number) => (le ? u32le(t, at) : u32be(t, at));
  if (r16(2) !== 42) return undefined;
  const ifd = r32(4);
  if (ifd + 2 > t.length) return undefined;
  const count = r16(ifd);
  for (let i = 0; i < count; i++) {
    const e = ifd + 2 + i * 12;
    if (e + 12 > t.length) return undefined;
    if (r16(e) === 0x0112 && r16(e + 2) === 3) {
      const v = r16(e + 8);
      return v >= 1 && v <= 8 ? v : undefined;
    }
  }
  return undefined;
}

/** A TIFF block that says only an orientation (big-endian, one entry): what EXIF keeps of a photo. */
export function orientationTiff(o: number): Uint8Array {
  return Uint8Array.from([0x4d, 0x4d, 0, 42, 0, 0, 0, 8, 0, 1, 0x01, 0x12, 0, 3, 0, 0, 0, 1, (o >> 8) & 0xff, o & 0xff, 0, 0, 0, 0, 0, 0]);
}

// ---- JPEG ----

const EXIF_ID = 'Exif\0\0';
/** A frame header (SOFn): C0–CF but DHT (C4), JPG (C8) and DAC (CC). */
const isSof = (m: number) => m >= 0xc0 && m <= 0xcf && m !== 0xc4 && m !== 0xc8 && m !== 0xcc;

interface Segment { marker: number; start: number; end: number }

/** A JPEG's width × height from its frame header, or undefined when `head` does not reach it. */
export function jpegPixels(head: Uint8Array): number | undefined {
  const b = head;
  if (b[0] !== 0xff || b[1] !== 0xd8) return undefined;
  let i = 2;
  for (let n = 0; n < 4096 && i + 4 <= b.length; n++) {
    if (b[i] !== 0xff) return undefined;
    while (b[i] === 0xff) i++;
    const marker = b[i++]!;
    if (marker === 0x01 || (marker >= 0xd0 && marker <= 0xd7)) continue;
    if (marker === 0xd9 || marker === 0xda || i + 2 > b.length) return undefined;
    const len = u16be(b, i);
    if (len < 2) return undefined;
    if (isSof(marker)) return i + 7 <= b.length ? u16be(b, i + 3) * u16be(b, i + 5) : undefined;
    i += len;
  }
  return undefined;
}

/** The JPEG with its metadata removed, its pixels byte for byte; undefined for one that is not well formed. */
function stripJpeg(b: Uint8Array): Uint8Array | undefined {
  const parts: Uint8Array[] = [b.subarray(0, 2)];
  let orientation: number | undefined;
  let exifAt: number | undefined;
  const keep = (s: Segment) => parts.push(b.subarray(s.start, s.end));
  let i = 2;
  // Segments, then each scan's entropy-coded data up to the next marker, until the end of the image. Anything after it (a phone's
  // motion-photo video, the other pictures of a multi-picture file) is dropped with the rest.
  for (let guard = 0; guard < 1 << 20; guard++) {
    if (i + 2 > b.length || b[i] !== 0xff) return undefined;
    // Fill bytes before a marker are dropped: a kept segment starts at its own 0xFF (agent-249's M1: the JFIF copy reads from there).
    while (b[i + 1] === 0xff) i++;
    const start = i;
    i++;
    const marker = b[i];
    if (marker === undefined) return undefined;
    i++;
    if (marker === 0xd9) { parts.push(Uint8Array.of(0xff, 0xd9)); return finishJpeg(parts, orientation, exifAt); }
    if (marker === 0xd8 || marker === 0x01 || (marker >= 0xd0 && marker <= 0xd7)) return undefined;
    if (i + 2 > b.length) return undefined;
    const len = u16be(b, i);
    if (len < 2 || i + len > b.length) return undefined;
    const s: Segment = { marker, start, end: i + len };
    const data = i + 2;
    i += len;
    if (marker === 0xe0) {
      // JFIF stays, without its thumbnail (a thumbnail can show what a crop removed); JFXX (thumbnails only) goes.
      if (ascii(b, data, 'JFIF\0') && len >= 16) {
        const jfif = b.slice(s.start, s.start + 18);
        jfif[2] = 0; jfif[3] = 16; jfif[16] = 0; jfif[17] = 0;
        parts.push(jfif);
        exifAt ??= parts.length;
      }
      continue;
    }
    if (marker === 0xe1) {
      if (ascii(b, data, EXIF_ID)) orientation ??= tiffOrientation(b.subarray(data + 6, s.end));
      continue;
    }
    // Colour stays: an ICC profile (APP2) and Adobe's colour transform (APP14, needed to show a CMYK JPEG right).
    if (marker === 0xe2) { if (ascii(b, data, 'ICC_PROFILE\0')) keep(s); continue; }
    if (marker === 0xee) { if (ascii(b, data, 'Adobe')) keep(s); continue; }
    if ((marker >= 0xe3 && marker <= 0xef) || marker === 0xfe) continue;
    keep(s);
    if (marker === 0xda) {
      // The scan's data runs to the next marker that is not a stuffed byte, a restart or a fill.
      let k = i;
      while (k + 1 < b.length) {
        if (b[k] === 0xff) {
          const next = b[k + 1]!;
          if (next !== 0x00 && next !== 0xff && !(next >= 0xd0 && next <= 0xd7)) break;
        }
        k++;
      }
      if (k + 1 >= b.length) return undefined;
      parts.push(b.subarray(i, k));
      i = k;
    }
  }
  return undefined;
}

function finishJpeg(parts: Uint8Array[], orientation: number | undefined, exifAt: number | undefined): Uint8Array {
  if (orientation !== undefined && orientation !== 1) {
    const tiff = orientationTiff(orientation);
    const len = 2 + EXIF_ID.length + tiff.length;
    const app1 = join([Uint8Array.of(0xff, 0xe1, len >> 8, len & 0xff), Uint8Array.from(EXIF_ID, (c) => c.charCodeAt(0)), tiff]);
    parts.splice(exifAt ?? 1, 0, app1);
  }
  return join(parts);
}

// ---- PNG ----

/** The chunks a PNG keeps: the image, its colour and transparency, its pixel density, and an animated PNG's frames. */
const PNG_KEEP = new Set(['IHDR', 'PLTE', 'IDAT', 'IEND', 'tRNS', 'gAMA', 'cHRM', 'sRGB', 'iCCP', 'sBIT', 'cICP', 'mDCv', 'cLLi', 'pHYs',
  'bKGD', 'hIST', 'acTL', 'fcTL', 'fdAT']);

const CRC_TABLE = (() => {
  const t = new Uint32Array(256);
  for (let n = 0; n < 256; n++) {
    let c = n;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    t[n] = c >>> 0;
  }
  return t;
})();
function crc32(parts: readonly Uint8Array[]): number {
  let c = 0xffffffff;
  for (const p of parts) for (const x of p) c = CRC_TABLE[(c ^ x) & 0xff]! ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}
function pngChunk(type: string, data: Uint8Array): Uint8Array {
  const head = new Uint8Array(8);
  const v = new DataView(head.buffer);
  v.setUint32(0, data.length);
  for (let i = 0; i < 4; i++) head[4 + i] = type.charCodeAt(i);
  const crc = new Uint8Array(4);
  new DataView(crc.buffer).setUint32(0, crc32([head.subarray(4), data]));
  return join([head, data, crc]);
}

/** The PNG with only the chunks it needs to show (an unknown critical chunk stays: the image needs it); undefined if not well formed. */
function stripPng(b: Uint8Array): Uint8Array | undefined {
  const parts: Uint8Array[] = [b.subarray(0, 8)];
  let i = 8;
  while (i + 12 <= b.length) {
    const len = u32be(b, i);
    const end = i + 12 + len;
    if (end > b.length) return undefined;
    const type = String.fromCharCode(b[i + 4]!, b[i + 5]!, b[i + 6]!, b[i + 7]!);
    if (type === 'eXIf') {
      const o = tiffOrientation(b.subarray(i + 8, i + 8 + len));
      if (o !== undefined && o !== 1) parts.push(pngChunk('eXIf', orientationTiff(o)));
    } else if (PNG_KEEP.has(type) || !(b[i + 4]! & 0x20)) {
      parts.push(b.subarray(i, end));
    }
    i = end;
    // Anything after the image's end goes.
    if (type === 'IEND') return join(parts);
  }
  return undefined;
}

// ---- WebP ----

const WEBP_KEEP = new Set(['VP8 ', 'VP8L', 'VP8X', 'ALPH', 'ANIM', 'ANMF', 'ICCP']);

/** A WebP's width × height from its first chunk, or undefined when `head` does not say. */
export function webpPixels(head: Uint8Array): number | undefined {
  if (!ascii(head, 0, 'RIFF') || !ascii(head, 8, 'WEBP')) return undefined;
  if (ascii(head, 12, 'VP8X') && head.length >= 30) return (u24le(head, 24) + 1) * (u24le(head, 27) + 1);
  if (ascii(head, 12, 'VP8 ') && head.length >= 30 && head[23] === 0x9d && head[24] === 0x01 && head[25] === 0x2a) {
    return (u16le(head, 26) & 0x3fff) * (u16le(head, 28) & 0x3fff);
  }
  if (ascii(head, 12, 'VP8L') && head.length >= 25 && head[20] === 0x2f) {
    const v = u32le(head, 21);
    return ((v & 0x3fff) + 1) * (((v >>> 14) & 0x3fff) + 1);
  }
  return undefined;
}

/** The WebP without its EXIF, XMP and any chunk it does not need to show, its flags saying so; undefined if not well formed. */
function stripWebp(b: Uint8Array): Uint8Array | undefined {
  if (!ascii(b, 0, 'RIFF') || !ascii(b, 8, 'WEBP')) return undefined;
  const end = Math.min(b.length, 8 + u32le(b, 4));
  const parts: Uint8Array[] = [];
  let i = 12;
  while (i + 8 <= end) {
    const size = u32le(b, i + 4);
    const next = i + 8 + size + (size & 1);
    if (i + 8 + size > end) return undefined;
    const fourcc = String.fromCharCode(b[i]!, b[i + 1]!, b[i + 2]!, b[i + 3]!);
    if (WEBP_KEEP.has(fourcc)) {
      const chunk = b.slice(i, Math.min(next, end));
      // VP8X's flags: no EXIF (bit 3), no XMP (bit 2) any more.
      if (fourcc === 'VP8X' && size >= 1) chunk[8] = chunk[8]! & ~0x0c;
      parts.push(chunk);
    }
    i = next;
  }
  if (parts.length === 0) return undefined;
  const body = join(parts);
  const head = Uint8Array.from('RIFF\0\0\0\0WEBP', (c) => c.charCodeAt(0));
  new DataView(head.buffer).setUint32(4, 4 + body.length, true);
  return join([head, body]);
}

// ---- The window's two calls ----

/** An image's width × height read from its header before decoding, or undefined when its header does not say (within `head`). */
export function imagePixels(head: Uint8Array, type: Kind): number | undefined {
  if (type === 'image/png') {
    if (head.length < 24) return undefined;
    return u32be(head, 16) * u32be(head, 20);
  }
  return type === 'image/jpeg' ? jpegPixels(head) : webpPixels(head);
}

/** The image without its metadata (its pixels' bytes untouched; a photo's orientation kept), or undefined when it is not well formed. */
export function stripImageMeta(bytes: Uint8Array, type: Kind): Uint8Array | undefined {
  try {
    return type === 'image/jpeg' ? stripJpeg(bytes) : type === 'image/png' ? stripPng(bytes) : stripWebp(bytes);
  } catch {
    return undefined;
  }
}
