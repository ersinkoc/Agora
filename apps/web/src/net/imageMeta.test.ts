// t-11708 follow-ups (agent-249's N2, N4): an image reaches an agent without what it says besides its pixels, and a JPEG's or a WebP's size
// is read before it is decoded. The files here are built byte by byte: every place a photo keeps its metadata holds a SECRET marker,
// which must not survive, and the pixel data must come out byte for byte.
import { crc32 } from 'node:zlib';
import { describe, expect, it } from 'vitest';
import { ATTACH_MAX_PIXELS, prepareImage } from './attachImage';
import { imagePixels, jpegPixels, orientationTiff, stripImageMeta, tiffOrientation, webpPixels } from './imageMeta';

const bytes = (...parts: (number[] | string | Uint8Array)[]) => {
  const out: number[] = [];
  for (const p of parts) {
    if (typeof p === 'string') for (const c of p) out.push(c.charCodeAt(0));
    else out.push(...p);
  }
  return Uint8Array.from(out);
};
const be16 = (n: number) => [n >> 8, n & 0xff];
const be32 = (n: number) => [(n >>> 24) & 0xff, (n >> 16) & 0xff, (n >> 8) & 0xff, n & 0xff];
const le32 = (n: number) => [n & 0xff, (n >> 8) & 0xff, (n >> 16) & 0xff, (n >>> 24) & 0xff];
const text = (b: Uint8Array) => String.fromCharCode(...b);
const segment = (marker: number, ...data: (number[] | string | Uint8Array)[]) => {
  const body = bytes(...data);
  return bytes([0xff, marker], be16(body.length + 2), body);
};

// A TIFF block as a camera writes one: IFD0 with an orientation and a pointer to a GPS IFD that names a datum.
const cameraTiff = (orientation: number) => bytes(
  'MM', [0, 42], be32(8),
  be16(2),
  [0x01, 0x12], be16(3), be32(1), be16(orientation), [0, 0],
  [0x88, 0x25], be16(4), be32(1), be32(38),
  be32(0),
  // GPS IFD at 38: GPSMapDatum (0x0012), ASCII, 18 bytes at 56.
  be16(1), [0x00, 0x12], be16(2), be32(18), be32(56), be32(0),
  'SECRET-GPS-DATUM\0\0',
);

const SCAN_1 = [0x12, 0xff, 0x00, 0x34, 0xff, 0xd0, 0x56, 0x78];
const SCAN_2 = [0x9a, 0xff, 0x00, 0xbc];
const jpeg = (o: { orientation?: number; trailing?: boolean } = {}) => bytes(
  [0xff, 0xd8],
  segment(0xe0, 'JFIF\0', [1, 2], [1], be16(72), be16(72), [1, 1], [0xaa, 0xbb, 0xcc]),
  segment(0xe1, 'Exif\0\0', cameraTiff(o.orientation ?? 6)),
  segment(0xe1, 'http://ns.adobe.com/xap/1.0/\0<x:xmpmeta>SECRET-XMP</x:xmpmeta>'),
  segment(0xe2, 'ICC_PROFILE\0', [1, 1], 'colour'),
  segment(0xe2, 'MPF\0SECRET-MPF'),
  segment(0xed, 'Photoshop 3.0\0SECRET-IPTC'),
  segment(0xee, 'Adobe', [0, 100, 0, 0, 0, 0, 1]),
  segment(0xfe, 'SECRET-COMMENT'),
  segment(0xdb, [0], new Uint8Array(64).fill(1)),
  segment(0xc2, [8], be16(3000), be16(4000), [1, 1, 0x11, 0]),
  segment(0xc4, [0], new Uint8Array(17).fill(0)),
  segment(0xda, [1, 1, 0, 0, 63, 0]),
  SCAN_1,
  segment(0xe1, 'Exif\0\0SECRET-BETWEEN-SCANS'),
  segment(0xc4, [0x10], new Uint8Array(17).fill(0)),
  segment(0xda, [1, 1, 0, 1, 63, 0]),
  SCAN_2,
  [0xff, 0xd9],
  o.trailing === false ? [] : 'SECRET-MOTION-PHOTO-VIDEO',
);

describe('a JPEG without its metadata', () => {
  it('keeps the frame, tables and every scan byte for byte, and nothing else of what a camera wrote', () => {
    const out = stripImageMeta(jpeg(), 'image/jpeg');
    expect(out).toBeDefined();
    const s = text(out!);
    expect(s).not.toMatch(/SECRET/);
    expect([...out!.subarray(0, 2)]).toEqual([0xff, 0xd8]);
    expect([...out!.subarray(-2)]).toEqual([0xff, 0xd9]);
    // The pixels: the frame header, both scans and the tables between them, as they were.
    const original = text(jpeg());
    for (const part of [segment(0xdb, [0], new Uint8Array(64).fill(1)), segment(0xc2, [8], be16(3000), be16(4000), [1, 1, 0x11, 0]),
      bytes(segment(0xda, [1, 1, 0, 0, 63, 0]), SCAN_1), bytes(segment(0xc4, [0x10], new Uint8Array(17).fill(0)), segment(0xda, [1, 1, 0, 1, 63, 0]), SCAN_2, [0xff, 0xd9])]) {
      expect(original).toContain(text(part));
      expect(s).toContain(text(part));
    }
    // Colour stays: the ICC profile and Adobe's transform.
    expect(s).toContain('ICC_PROFILE\0');
    expect(s).toContain('Adobe');
    // JFIF stays, its thumbnail gone.
    expect(s).toContain(text(segment(0xe0, 'JFIF\0', [1, 2], [1], be16(72), be16(72), [0, 0])));
    expect(s).not.toContain(text(bytes([0xaa, 0xbb, 0xcc])));
  });

  it('drops fill bytes before a marker, so the kept JFIF is read from its own start (agent-249 M1)', () => {
    const j = jpeg();
    const filled = bytes(j.subarray(0, 2), [0xff], j.subarray(2));
    const out = stripImageMeta(filled, 'image/jpeg')!;
    expect(text(out)).toBe(text(stripImageMeta(j, 'image/jpeg')!));
    expect([...out.subarray(0, 11)]).toEqual([0xff, 0xd8, 0xff, 0xe0, 0x00, 0x10, 0x4a, 0x46, 0x49, 0x46, 0x00]);
  });

  it('keeps the orientation alone, so a photo still shows upright, and none when it is upright already', () => {
    const out = stripImageMeta(jpeg({ orientation: 6 }), 'image/jpeg')!;
    const at = text(out).indexOf('Exif\0\0');
    expect(at).toBeGreaterThan(0);
    // Right after JFIF, as a camera's EXIF would be.
    expect(out[at - 4]).toBe(0xff);
    expect(out[at - 3]).toBe(0xe1);
    expect(tiffOrientation(out.subarray(at + 6, at + 6 + 26))).toBe(6);
    expect(text(out).split('Exif').length - 1).toBe(1);
    expect(text(stripImageMeta(jpeg({ orientation: 1 }), 'image/jpeg')!)).not.toContain('Exif');
  });

  it('reads its pixel size from the frame header, past the metadata', () => {
    expect(jpegPixels(jpeg())).toBe(4000 * 3000);
    expect(imagePixels(jpeg(), 'image/jpeg')).toBe(4000 * 3000);
    // A head that ends before the frame header does not say.
    expect(jpegPixels(jpeg().subarray(0, 200))).toBeUndefined();
  });

  it('is undefined for one that is not well formed (it is then redrawn or refused)', () => {
    const j = jpeg({ trailing: false });
    expect(stripImageMeta(j.subarray(0, j.length - 2), 'image/jpeg')).toBeUndefined();
    expect(stripImageMeta(j.subarray(0, 40), 'image/jpeg')).toBeUndefined();
    expect(stripImageMeta(bytes([0xff, 0xd8, 0x00, 0x01]), 'image/jpeg')).toBeUndefined();
  });
});

const chunk = (type: string, data: Uint8Array | number[] | string) => {
  const d = bytes(typeof data === 'string' ? data : [...data]);
  const typed = bytes(type, d);
  return bytes(be32(d.length), typed, be32(crc32(typed)));
};
const IHDR = chunk('IHDR', bytes(be32(5000), be32(4000), [8, 6, 0, 0, 0]));
const IDAT = chunk('IDAT', [0x78, 0x9c, 1, 2, 3]);
const IEND = chunk('IEND', []);
const PNG_SIG = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];

describe('a PNG without its metadata', () => {
  const png = bytes(PNG_SIG, IHDR, chunk('sRGB', [0]), chunk('tEXt', 'Comment\0SECRET-TEXT'), chunk('eXIf', cameraTiff(3)),
    chunk('iTXt', 'XML:com.adobe.xmp\0\0\0\0\0SECRET-XMP'), chunk('zTXt', 'Raw\0\0SECRET-Z'), chunk('tIME', [7, 234, 12, 20, 9, 0, 0]),
    chunk('prVt', 'SECRET-PRIVATE'), IDAT, IEND, 'SECRET-AFTER-END');

  it('keeps the chunks it needs to show, byte for byte, and an orientation of its own', () => {
    const out = stripImageMeta(png, 'image/png')!;
    expect(text(out)).not.toMatch(/SECRET|tEXt|iTXt|zTXt|tIME|prVt/);
    expect(text(out)).toBe(text(bytes(PNG_SIG, IHDR, chunk('sRGB', [0]), chunk('eXIf', orientationTiff(3)), IDAT, IEND)));
    // The new eXIf's checksum, as zlib computes it.
    expect(crc32(bytes('eXIf', orientationTiff(3)))).toBe(0x845f64ce);
    expect(imagePixels(png, 'image/png')).toBe(5000 * 4000);
  });

  it('keeps an unknown critical chunk (the image needs it) and is undefined for a cut one', () => {
    const odd = bytes(PNG_SIG, IHDR, chunk('ABCD', [1]), IDAT, IEND);
    expect(text(stripImageMeta(odd, 'image/png')!)).toBe(text(odd));
    expect(stripImageMeta(odd.subarray(0, odd.length - 6), 'image/png')).toBeUndefined();
  });
});

const riffChunk = (fourcc: string, data: number[] | Uint8Array | string) => {
  const d = bytes(typeof data === 'string' ? data : [...data]);
  return bytes(fourcc, le32(d.length), d, d.length & 1 ? [0] : []);
};
const riff = (...chunks: Uint8Array[]) => {
  const body = bytes(...chunks);
  return bytes('RIFF', le32(4 + body.length), 'WEBP', body);
};
// VP8X: flags (ICC 0x20, alpha 0x10, EXIF 0x08, XMP 0x04), 3 reserved bytes, canvas width − 1 and height − 1 (24 bits each).
const vp8x = (flags: number, w: number, h: number) => riffChunk('VP8X', [flags, 0, 0, 0, (w - 1) & 0xff, ((w - 1) >> 8) & 0xff, (w - 1) >> 16, (h - 1) & 0xff, ((h - 1) >> 8) & 0xff, (h - 1) >> 16]);
const VP8 = riffChunk('VP8 ', [0x50, 0x01, 0x00, 0x9d, 0x01, 0x2a, 0x40, 0x06, 0xb0, 0x04, 1, 2, 3]);

describe('a WebP without its metadata', () => {
  it('drops EXIF, XMP and unknown chunks, says so in its flags, and keeps the image and its colour', () => {
    const webp = riff(vp8x(0x2c, 1600, 1200), riffChunk('ICCP', 'colour'), VP8, riffChunk('EXIF', cameraTiff(6)), riffChunk('XMP ', 'SECRET-XMP'), riffChunk('ZZZZ', 'SECRET-Z'));
    const out = stripImageMeta(webp, 'image/webp')!;
    expect(text(out)).not.toMatch(/SECRET|EXIF|XMP /);
    expect(text(out)).toBe(text(riff(vp8x(0x20, 1600, 1200), riffChunk('ICCP', 'colour'), VP8)));
    expect(webpPixels(webp)).toBe(1600 * 1200);
  });

  it('reads the size of a lossy and a lossless one, and none from a short head', () => {
    expect(webpPixels(riff(VP8))).toBe(1600 * 1200);
    // VP8L: signature 0x2f, then width − 1 and height − 1 in 14 bits each.
    const v = (799) | (599 << 14);
    expect(webpPixels(riff(riffChunk('VP8L', [0x2f, ...le32(v), 0, 0, 0])))).toBe(800 * 600);
    expect(webpPixels(riff(VP8).subarray(0, 20))).toBeUndefined();
    expect(stripImageMeta(bytes('RIFF', le32(4), 'WEBP'), 'image/webp')).toBeUndefined();
  });
});

// What the window sends: prepareImage with no canvas (as here), so a file is cleaned without being redrawn.
describe('an image on its way to an agent', () => {
  // A Blob whose whole-file read throws: only `slice` (the head) may be read before a refusal (agent-249's M2).
  const unread = (head: Uint8Array, size: number) => ({
    size,
    slice: (a: number, b: number) => new Blob([head.slice(a, b) as BlobPart]),
    arrayBuffer: () => { throw new Error('the whole file was read'); },
  }) as unknown as Blob;
  const jpegOf = (w: number, h: number) => bytes([0xff, 0xd8], segment(0xe1, 'Exif\0\0', cameraTiff(1)), segment(0xc0, [8], be16(h), be16(w), [1, 1, 0x11, 0]));

  it('arrives without its location, camera data, comments and thumbnails, its pixels and orientation kept', async () => {
    const ready = await prepareImage(new Blob([jpeg() as BlobPart]));
    expect('bytes' in ready && ready.type).toBe('image/jpeg');
    const sent = 'bytes' in ready ? ready.bytes : new Uint8Array();
    expect(text(sent)).not.toMatch(/SECRET/);
    expect(text(sent)).toBe(text(stripImageMeta(jpeg(), 'image/jpeg')!));
    const png = await prepareImage(new Blob([bytes(PNG_SIG, IHDR, chunk('tEXt', 'GPS\0SECRET'), IDAT, IEND) as BlobPart]));
    expect('bytes' in png && text(png.bytes)).toBe(text(bytes(PNG_SIG, IHDR, IDAT, IEND)));
  });

  it("refuses a JPEG or WebP of too many pixels by its header, before reading the file, and one whose header does not say", async () => {
    expect(jpegPixels(jpegOf(20000, 20000))).toBeGreaterThan(ATTACH_MAX_PIXELS);
    expect(await prepareImage(unread(jpegOf(20000, 20000), 5_000_000))).toEqual({ refused: 'too-large' });
    expect(await prepareImage(unread(riff(vp8x(0, 20000, 20000)), 5_000_000))).toEqual({ refused: 'too-large' });
    // One whose header does not say its size, read whole, still does not: refused, never decoded.
    expect(await prepareImage(new Blob([jpegOf(20000, 20000).subarray(0, 30) as BlobPart]))).toEqual({ refused: 'other' });
    expect(await prepareImage(new Blob([jpegOf(4000, 3000) as BlobPart]))).toEqual({ refused: 'other' });
  });

  it('finds a frame header past the first 1 MiB in the whole file (agent-249 N1), and refuses that one too when it is too big', async () => {
    const pad = Array.from({ length: 20 }, () => segment(0xe2, 'ICC_PROFILE\0', new Uint8Array(65000)));
    const deep = (w: number, h: number) => bytes([0xff, 0xd8], ...pad, segment(0xc0, [8], be16(h), be16(w), [1, 1, 0x11, 0]));
    expect(deep(10, 10).length).toBeGreaterThan(1024 * 1024);
    expect(jpegPixels(deep(10, 10).subarray(0, 1024 * 1024))).toBeUndefined();
    expect(await prepareImage(new Blob([deep(20000, 20000) as BlobPart]))).toEqual({ refused: 'too-large' });
    // A small one gets past the size check (and is refused here only because it has no scan to keep).
    expect(jpegPixels(deep(10, 10))).toBe(100);
  });

  it('refuses one whose metadata cannot be read when it cannot be redrawn either: it never goes with it', async () => {
    const cut = jpeg({ trailing: false });
    expect(await prepareImage(new Blob([cut.subarray(0, cut.length - 2) as BlobPart]))).toEqual({ refused: 'other' });
  });
});
