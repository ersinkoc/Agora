import { beforeEach, describe, expect, it, vi } from 'vitest';
import { askPicture, forgetPictures, leavePicture, pictureOf, PICTURES_MISSING_MAX, PIECE_BYTES, type PictureSource } from './chatPictures';
import type { ChatImageLine } from './chat';

vi.mock('./viewImage', () => ({ sentPicture: async (bytes: Uint8Array, type: string) => ({ small: `data:${type}`, width: 1, height: 1, large: { bytes, type } }) }));

const line = (n: number, size = 3): ChatImageLine => ({ id: n.toString(16).padStart(2, '0').repeat(16), mime: 'image/png', size });
const settle = async () => { for (let i = 0; i < 20; i++) await new Promise((r) => setTimeout(r, 0)); };
beforeEach(forgetPictures);

/** What has them in view. */
const here = {};

/** A machine that holds `sizes[n]` bytes for picture n; how many reads were open at once is counted. */
function machine(sizes: Record<number, number>) {
  const asked: string[] = [];
  const seen = { open: 0, most: 0 };
  const source: PictureSource = {
    key: 'laptop/agent-1',
    read: async (id, index) => {
      asked.push(`${id[0]}:${index}`);
      seen.most = Math.max(seen.most, ++seen.open);
      await new Promise((r) => setTimeout(r, 0));
      seen.open -= 1;
      const size = sizes[id[0]!];
      if (size === undefined) throw Object.assign(new Error('x'), { code: 'attach.unknown' });
      if (size < 0) throw Object.assign(new Error('x'), { code: 'node.offline' });
      return { mime: 'image/png', size, total: Math.ceil(size / PIECE_BYTES), data: new Uint8Array(Math.min(PIECE_BYTES, size - index * PIECE_BYTES)).fill(index + 1) };
    },
  };
  return { source, asked, seen };
}

describe('the pictures of a conversation', () => {
  it('are asked for once each, one read at a time', async () => {
    const m = machine({ 1: 3, 2: 3, 3: 3 });
    for (const n of [1, 2, 3, 1]) askPicture(m.source, line(n), here);
    expect(pictureOf(m.source, line(1))?.state).toBe('loading');
    await settle();
    expect(m.asked).toEqual(['1:0', '2:0', '3:0']);
    expect(m.seen.most).toBe(1);
    expect([1, 2, 3].map((n) => pictureOf(m.source, line(n))?.state)).toEqual(['here', 'here', 'here']);
    // Another agent's conversation has none of them.
    expect(pictureOf({ ...m.source, key: 'laptop/agent-2' }, line(1))).toBeUndefined();
  });

  it('over one piece wait for a press, and come whole', async () => {
    const size = PIECE_BYTES * 2 + 5;
    const m = machine({ 1: size });
    askPicture(m.source, line(1, size), here);
    await settle();
    expect(m.asked).toEqual([]);
    askPicture(m.source, line(1, size));
    await settle();
    expect(m.asked).toEqual(['1:0', '1:1', '1:2']);
    const got = pictureOf(m.source, line(1, size));
    const bytes = got?.state === 'here' ? got.picture.large!.bytes : new Uint8Array();
    expect([bytes.length, bytes[0], bytes[PIECE_BYTES], bytes[size - 1]]).toEqual([size, 1, 2, 3]);
  });

  it('that are gone are not asked for again; one that did not come is, by a press or when it is back in view', async () => {
    const sizes: Record<number, number> = { 2: -1 };
    const m = machine(sizes);
    askPicture(m.source, line(1), here);
    askPicture(m.source, line(2), here);
    await settle();
    expect([1, 2].map((n) => pictureOf(m.source, line(n))?.state)).toEqual(['gone', 'failed']);
    askPicture(m.source, line(1));
    askPicture(m.source, line(2), here);
    await settle();
    expect(m.asked).toEqual(['1:0', '2:0']);
    leavePicture(m.source, line(2), here);
    sizes[2] = 3;
    askPicture(m.source, line(2), here);
    await settle();
    expect(pictureOf(m.source, line(2))?.state).toBe('here');
  });

  it('that left the view before their turn are not asked for, and a new session forgets one on its way', async () => {
    const m = machine({ 1: 3, 2: 3 });
    askPicture(m.source, line(1), here);
    askPicture(m.source, line(2), here);
    leavePicture(m.source, line(2), here);
    forgetPictures();
    await settle();
    expect(m.asked).toEqual(['1:0']);
    expect(pictureOf(m.source, line(1))).toBeUndefined();
    // Nor does who looked before count: the only one who looks now leaves, and the second is not asked for.
    const later = {};
    for (const n of [1, 2]) askPicture(m.source, line(n), later);
    leavePicture(m.source, line(2), later);
    askPicture(m.source, line(2), here);
    forgetPictures();
    for (const n of [1, 2]) askPicture(m.source, line(n), later);
    leavePicture(m.source, line(2), later);
    await settle();
    expect(m.asked.filter((a) => a.startsWith('2'))).toEqual([]);
  });

  it('whose pieces do not add up are not drawn', async () => {
    const m = machine({ 1: 3 });
    const lying: PictureSource = { key: 'laptop/agent-3', read: async (id, index) => ({ ...(await m.source.read(id, index)), total: 9 }) };
    askPicture(lying, line(1), here);
    await settle();
    expect(pictureOf(lying, line(1))?.state).toBe('failed');
  });

  it('are never larger than the conversation said, nor change their size on the way', async () => {
    const asked: number[] = [];
    const says = (sizes: number[]): PictureSource => ({ key: 'laptop/agent-3', read: async (_, index) => {
      asked.push(index);
      const size = sizes[index]!;
      return { mime: 'image/png', size, total: Math.ceil(size / PIECE_BYTES), data: new Uint8Array(Math.min(PIECE_BYTES, size - index * PIECE_BYTES)) };
    } });
    // Three bytes in the conversation, two pieces on the machine: nobody pressed, so the second is not asked for.
    askPicture(says([PIECE_BYTES + 1, PIECE_BYTES + 1]), line(1), here);
    await settle();
    expect([asked, pictureOf(says([]), line(1))?.state]).toEqual([[0], 'failed']);
    asked.length = 0;
    const two = line(2, PIECE_BYTES + 1);
    askPicture(says([PIECE_BYTES + 1, PIECE_BYTES * 2 + 1, PIECE_BYTES * 2 + 1]), two);
    await settle();
    expect([asked, pictureOf(says([]), two)?.state]).toEqual([[0, 1], 'failed']);
  });

  it('shown in two places are asked for until neither has them in view', async () => {
    const m = machine({ 1: 3, 2: 3, 3: 3 });
    const history = {};
    askPicture(m.source, line(1), here);
    for (const n of [2, 3]) for (const viewer of [here, history]) askPicture(m.source, line(n), viewer);
    leavePicture(m.source, line(2), history);
    for (const viewer of [here, history]) leavePicture(m.source, line(3), viewer);
    await settle();
    expect(m.asked).toEqual(['1:0', '2:0']);
    expect([2, 3].map((n) => pictureOf(m.source, line(n))?.state)).toEqual(['here', undefined]);
  });

  it('that did not come after they left the view are asked for by themselves when they are back', async () => {
    const sizes: Record<number, number> = { 1: -1 };
    const m = machine(sizes);
    askPicture(m.source, line(1), here);
    leavePicture(m.source, line(1), here);
    await settle();
    sizes[1] = 3;
    askPicture(m.source, line(1), here);
    await settle();
    expect([m.asked, pictureOf(m.source, line(1))?.state]).toEqual([['1:0', '1:0'], 'here']);
  });

  it('that are gone are remembered up to a bound, the newest', async () => {
    // It answers without a timer: Windows' shortest one is 15 ms, and there are 201 of them.
    const asked: string[] = [];
    const m = { asked, source: { ...machine({}).source, read: async (id: Uint8Array) => { asked.push(`${id[0]}`); throw Object.assign(new Error('x'), { code: 'attach.unknown' }); } } };
    const nth = (n: number): ChatImageLine => ({ ...line(1), id: n.toString(16).padStart(32, '0') });
    for (let n = 0; n <= PICTURES_MISSING_MAX; n++) askPicture(m.source, nth(n), here);
    await vi.waitFor(() => expect(m.asked).toHaveLength(PICTURES_MISSING_MAX + 1), 5000);
    await settle();
    expect([0, 1, PICTURES_MISSING_MAX].map((n) => pictureOf(m.source, nth(n))?.state)).toEqual([undefined, 'gone', 'gone']);
  });
});
