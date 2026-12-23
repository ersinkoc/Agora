// ADR-0199 (t-11708): the window's early checks of an image before it goes to an agent's node: the type by its bytes, the 2048 px fit, the
// 512 KiB chunks and the words for the node's stable codes.
import { describe, expect, it } from 'vitest';
import { ATTACH_CHUNK_BYTES, ATTACH_MAX_PIXELS, ATTACH_READ_MAX_BYTES, pngPixels, prepareImage, REFUSAL_KEY, attachmentId, chunksOf, fitLongestSide, imagePathText, refusalOf, sniffImage, uploadImage } from './attachImage';

const bytes = (...xs: number[]) => new Uint8Array(xs);
const ascii = (s: string) => new TextEncoder().encode(s);

describe('sniffImage', () => {
  it('names PNG, JPEG, GIF and WebP by their leading bytes', () => {
    expect(sniffImage(bytes(0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0))).toBe('image/png');
    expect(sniffImage(bytes(0xff, 0xd8, 0xff, 0xe0))).toBe('image/jpeg');
    expect(sniffImage(ascii('GIF89a......'))).toBe('image/gif');
    expect(sniffImage(ascii('GIF87a......'))).toBe('image/gif');
    expect(sniffImage(ascii('RIFF\x10\x00\x00\x00WEBPVP8 '))).toBe('image/webp');
  });

  it('refuses anything else, whatever its name or declared type: an SVG, text, a WAV, a short head', () => {
    expect(sniffImage(ascii('<svg xmlns="http://www.w3.org/2000/svg">'))).toBeUndefined();
    expect(sniffImage(ascii('<?xml version="1.0"?><svg'))).toBeUndefined();
    expect(sniffImage(ascii('hello, this is text'))).toBeUndefined();
    expect(sniffImage(ascii('RIFF\x10\x00\x00\x00WAVEfmt '))).toBeUndefined();
    expect(sniffImage(ascii('GIF89'))).toBeUndefined();
    expect(sniffImage(bytes(0x89, 0x50, 0x4e))).toBeUndefined();
    expect(sniffImage(new Uint8Array())).toBeUndefined();
  });
});

describe('fitLongestSide', () => {
  it('keeps an image that fits, and brings the longest side of a larger one to 2048 keeping its shape', () => {
    expect(fitLongestSide(1920, 1080)).toBeUndefined();
    expect(fitLongestSide(2048, 100)).toBeUndefined();
    expect(fitLongestSide(4096, 2160)).toEqual({ width: 2048, height: 1080 });
    expect(fitLongestSide(1170, 2532)).toEqual({ width: 946, height: 2048 });
    expect(fitLongestSide(100000, 1)).toEqual({ width: 2048, height: 1 });
    expect(fitLongestSide(0, 5000)).toBeUndefined();
  });
});

describe('chunksOf', () => {
  it('cuts in order into 512 KiB pieces, the last one shorter, and keeps every byte', () => {
    const b = new Uint8Array(ATTACH_CHUNK_BYTES * 2 + 7).map((_, i) => i % 251);
    const parts = chunksOf(b);
    expect(parts.map((p) => p.length)).toEqual([ATTACH_CHUNK_BYTES, ATTACH_CHUNK_BYTES, 7]);
    const joined = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
    let at = 0;
    for (const p of parts) { joined.set(p, at); at += p.length; }
    expect(joined).toEqual(b);
    expect(chunksOf(new Uint8Array(ATTACH_CHUNK_BYTES)).length).toBe(1);
    expect(chunksOf(new Uint8Array()).length).toBe(1);
  });
});

describe('the checks and the words', () => {
  // A Blob whose whole-file read throws: only `slice` (the head) may be read before a refusal (agent-249's M2).
  const unread = (head: Uint8Array, size: number) => ({
    size,
    slice: (a: number, b: number) => new Blob([head.slice(a, b) as BlobPart]),
    arrayBuffer: () => { throw new Error('the whole file was read'); },
  }) as unknown as Blob;
  const png = (w: number, h: number) => {
    const b = new Uint8Array(24);
    b.set([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, 0x49, 0x48, 0x44, 0x52]);
    new DataView(b.buffer).setUint32(16, w);
    new DataView(b.buffer).setUint32(20, h);
    return b;
  };

  it('refuses by its first bytes, a file far too big and a PNG of too many pixels, without reading the file', async () => {
    expect(await prepareImage(unread(ascii('<svg xmlns="http://www.w3.org/2000/svg">'), 40))).toEqual({ refused: 'type' });
    expect(await prepareImage(unread(png(10, 10), ATTACH_READ_MAX_BYTES + 1))).toEqual({ refused: 'too-large' });
    expect(await prepareImage(unread(ascii('GIF89a\0\0\0\0\0\0'), 4 * 1024 ** 3))).toEqual({ refused: 'too-large' });
    expect(await prepareImage(unread(png(30000, 30000), 2000))).toEqual({ refused: 'too-large' });
    expect(pngPixels(png(2048, 1024))).toBe(2048 * 1024);
    expect(pngPixels(png(10000, 10000))).toBe(ATTACH_MAX_PIXELS);
    expect(pngPixels(new Uint8Array(12))).toBe(0);
  });

  it("reads the node's stable codes, the agent's 32 MiB apart from one image's 8", () => {
    expect(refusalOf('attach.type_unsupported')).toBe('type');
    expect(refusalOf('attach.too_many', '6')).toBe('too-many');
    expect(refusalOf('attach.too_large', '8')).toBe('too-large');
    expect(refusalOf('attach.too_large', 32)).toBe('agent-full');
    expect(refusalOf('attach.unknown')).toBe('other');
    expect(refusalOf('something.new')).toBe('other');
    expect(Object.values(REFUSAL_KEY).every((k) => k.startsWith('image-refused-'))).toBe(true);
  });

  it('gives every upload a fresh 16-byte id', () => {
    const a = attachmentId();
    const b = attachmentId();
    expect(a.length).toBe(16);
    expect(a).not.toEqual(b);
  });
});

describe('uploadImage', () => {
  const target = (answers: ((body: Record<string, any>) => unknown)[]) => {
    const sent: Record<string, any>[] = [];
    let n = 0;
    return {
      sent,
      t: {
        node: 'n1', agentId: 'agent-7',
        send: async (_node: string, body: Record<string, any>) => {
          sent.push(body);
          const r = answers[Math.min(n++, answers.length - 1)]!(body);
          if (r instanceof Error) throw r;
          return r as object;
        },
      },
    };
  };
  const err = (code: string, params: Record<string, string> = {}) => Object.assign(new Error(code), { code, params });
  const done = (b: Record<string, any>) => ({ agentAttach: { attachmentId: b.agentAttach.attachmentId, complete: b.agentAttach.index === b.agentAttach.total - 1, path: b.agentAttach.index === b.agentAttach.total - 1 ? '/data/attachments/agent-7/a1.png' : '', size: b.agentAttach.size } });

  it('sends the chunks in order under one id and gives the path of the last answer', async () => {
    const { t, sent } = target([done]);
    const bytes = new Uint8Array(ATTACH_CHUNK_BYTES + 10);
    const r = await uploadImage(t as never, bytes, 'image/png');
    expect(r).toEqual({ path: '/data/attachments/agent-7/a1.png' });
    expect(sent.map((b) => [b.agentAttach.index, b.agentAttach.total, b.agentAttach.data.length])).toEqual([[0, 2, ATTACH_CHUNK_BYTES], [1, 2, 10]]);
    expect(sent[0]!.agentAttach.attachmentId).toBe(sent[1]!.agentAttach.attachmentId);
    expect(sent[0]!.agentAttach).toMatchObject({ agentId: 'agent-7', mime: 'image/png', size: bytes.length });
  });

  it('sends a chunk once more on a lost answer, with the same id and index, then gives up in words', async () => {
    const lost = () => err('hub.unreachable');
    const once = target([lost, done]);
    expect(await uploadImage(once.t as never, new Uint8Array(5), 'image/gif')).toEqual({ path: '/data/attachments/agent-7/a1.png' });
    expect(once.sent.map((b) => b.agentAttach.index)).toEqual([0, 0]);
    const twice = target([lost]);
    expect(await uploadImage(twice.t as never, new Uint8Array(5), 'image/gif')).toEqual({ refused: 'other' });
    expect(twice.sent.length).toBe(2);
  });

  it("ends on the node's refusal without retrying, and on a grant question so the pane can ask", async () => {
    for (const [limit, refused] of [['16', 'uploads-busy'], ['64', 'files-full']] as const) {
      const full = target([() => err('attach.too_many', { limit })]);
      expect(await uploadImage(full.t as never, new Uint8Array(5), 'image/png')).toEqual({ refused });
      expect(full.sent).toHaveLength(1);
    }
    const big = target([() => err('attach.too_large', { limit: '32' })]);
    expect(await uploadImage(big.t as never, new Uint8Array(5), 'image/png')).toEqual({ refused: 'agent-full' });
    expect(big.sent.length).toBe(1);
    const grant = target([() => err('approval.grant_required')]);
    expect(await uploadImage(grant.t as never, new Uint8Array(5), 'image/png')).toEqual({ grant: true });
    expect(grant.sent.length).toBe(1);
    const noPath = target([() => ({ agentAttach: { complete: true, path: '' } })]);
    expect(await uploadImage(noPath.t as never, new Uint8Array(5), 'image/png')).toEqual({ refused: 'other' });
  });
});

describe('imagePathText', () => {
  it('quotes the path for the agent machine, adds the kind prefix and a space, never Enter', () => {
    expect(imagePathText('/home/a/.agora/attachments/agent-7/x1.png', false)).toBe('/home/a/.agora/attachments/agent-7/x1.png ');
    expect(imagePathText('/home/a b/attachments/x1.png', false)).toBe('"/home/a b/attachments/x1.png" ');
    expect(imagePathText('C:\\Users\\a\\attachments\\x1.png', true, '@')).toBe('@C:\\Users\\a\\attachments\\x1.png ');
    expect(imagePathText('/tmp/$(rm)/x.png', false)).toBeUndefined();
    expect(imagePathText('/tmp/a\nb.png', false)).toBeUndefined();
  });
});
