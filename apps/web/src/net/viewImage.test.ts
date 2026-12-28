// @vitest-environment jsdom
// t-16000: the copies of a sent picture. The canvas is a stand-in (jsdom draws nothing); real drawing is in scripts/e2e-image-paste.mjs.
import { afterEach, describe, expect, it, vi } from 'vitest';
import { LARGE_MAX_BYTES, saveName, sentPicture } from './viewImage';

afterEach(() => { vi.unstubAllGlobals(); vi.restoreAllMocks(); });

/** A browser that decodes every picture as `width` × `height` and writes `sizeOf(longest side)` bytes. */
function browser(width: number, height: number, sizeOf: (side: number) => number, writes = 'image/webp') {
  const close = vi.fn();
  vi.stubGlobal('createImageBitmap', async () => ({ width, height, close }));
  const drawn: string[] = [];
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockImplementation(() => ({ drawImage: () => {} }) as never);
  vi.spyOn(HTMLCanvasElement.prototype, 'toDataURL').mockImplementation(function (this: HTMLCanvasElement, type) { drawn.push(`${this.width}x${this.height}`); return `data:${type};base64,AA`; });
  vi.spyOn(HTMLCanvasElement.prototype, 'toBlob').mockImplementation(function (this: HTMLCanvasElement, done) {
    drawn.push(`${this.width}x${this.height}`);
    const blob = new Blob([new Uint8Array(sizeOf(Math.max(this.width, this.height)))], { type: writes });
    done(Object.assign(blob, { arrayBuffer: async () => new ArrayBuffer(blob.size) }));
  });
  return { drawn, close };
}

describe('the copies of a sent picture', () => {
  it('keeps what was sent as the large copy, and draws the small one at twice the bubble', async () => {
    const { drawn, close } = browser(1600, 800, () => 1);
    const sent = new Uint8Array(1000);
    const picture = await sentPicture(sent, 'image/png');
    expect(picture).toMatchObject({ width: 1600, height: 800, small: 'data:image/webp;base64,AA' });
    expect(picture!.large!.bytes).toBe(sent);
    expect(picture!.large!.type).toBe('image/png');
    expect(drawn).toEqual(['640x320']);
    expect(close).toHaveBeenCalledOnce();
  });

  it('draws one over the bound again, smaller until it fits, and says the type it was written in', async () => {
    const { drawn } = browser(2048, 1024, (side) => (side > 1300 ? LARGE_MAX_BYTES + 1 : 5), 'image/png');
    const picture = await sentPicture(new Uint8Array(LARGE_MAX_BYTES + 1), 'image/png');
    expect(drawn).toEqual(['640x320', '2048x1024', '1600x800', '1200x600']);
    expect(picture!.large).toEqual({ bytes: new Uint8Array(5), type: 'image/png' });
  });

  it('keeps the small copy alone when none fits, never makes a small picture larger, and gives nothing for what cannot be drawn', async () => {
    browser(100, 50, () => LARGE_MAX_BYTES + 1);
    const picture = await sentPicture(new Uint8Array(LARGE_MAX_BYTES + 1), 'image/gif');
    expect(picture).toEqual({ small: 'data:image/webp;base64,AA', width: 100, height: 50 });
    vi.stubGlobal('createImageBitmap', async () => { throw new Error('no picture'); });
    expect(await sentPicture(new Uint8Array(4), 'image/png')).toBeUndefined();
    vi.stubGlobal('createImageBitmap', undefined);
    expect(await sentPicture(new Uint8Array(4), 'image/png')).toBeUndefined();
  });

  it('saves under a name no system refuses, with the ending of what is saved', () => {
    expect(saveName('plan.PNG', 'image/webp')).toBe('plan.webp');
    expect(saveName('', 'image/jpeg')).toBe('image.jpg');
    expect(saveName('../..\\a:b?.png', 'image/png')).toBe('a b.png');
    expect(saveName('...', 'image/gif')).toBe('image.gif');
  });
});
