// ADR-0199 Amendment A (the window step): the window's own memory of the images it uploaded, by id.
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { addPicture, forgetSent, idHex, rememberSent, SENT_IMAGES_MAX, SENT_LARGE_BYTES, sentEra, sentImage, subscribeSent } from './sentImages';

const id = (n: number) => Uint8Array.from({ length: 16 }, (_, i) => (i === 15 ? n & 255 : i === 14 ? n >> 8 : 0));

describe('the images this window sent', () => {
  beforeEach(() => forgetSent());

  it('keys an upload id as lowercase hex', () => {
    expect(idHex(Uint8Array.of(0, 0xab, 0xff))).toBe('00abff');
  });

  it('remembers an upload by its id, and forgets the oldest past the bound', () => {
    rememberSent(id(0), { name: 'first.png', thumb: 'data:image/jpeg;base64,AA' });
    expect(sentImage(idHex(id(0)))).toEqual({ name: 'first.png', thumb: 'data:image/jpeg;base64,AA' });
    for (let n = 1; n <= SENT_IMAGES_MAX; n++) rememberSent(id(n), { name: '' });
    expect(sentImage(idHex(id(0)))).toBeUndefined();
    expect(sentImage(idHex(id(1)))).toEqual({ name: '' });
    expect(sentImage(idHex(id(SENT_IMAGES_MAX)))).toBeDefined();
  });

  it('keeps an id remembered again as the newest', () => {
    rememberSent(id(0), { name: 'a' });
    for (let n = 1; n < SENT_IMAGES_MAX; n++) rememberSent(id(n), { name: '' });
    rememberSent(id(0), { name: 'a' });
    rememberSent(id(SENT_IMAGES_MAX), { name: '' });
    expect(sentImage(idHex(id(0)))?.name).toBe('a');
    expect(sentImage(idHex(id(1)))).toBeUndefined();
  });

  // t-16000: the picture comes after its message, so the bubble is told.
  it('adds a picture to an upload it remembers and tells who draws it, but never to one forgotten or of the session before', () => {
    const drawn = vi.fn();
    const stop = subscribeSent(drawn);
    const picture = { small: 'data:image/webp;base64,AA', width: 4, height: 3 };
    addPicture(id(1), picture);
    expect([sentImage(idHex(id(1))), drawn.mock.calls.length]).toEqual([undefined, 0]);
    rememberSent(id(1), { name: 'a' });
    addPicture(id(1), picture);
    expect(sentImage(idHex(id(1)))).toEqual({ name: 'a', picture });
    expect(drawn).toHaveBeenCalledTimes(2);
    const before = sentEra();
    forgetSent();
    rememberSent(id(1), { name: 'b' });
    addPicture(id(1), picture, before);
    expect(sentImage(idHex(id(1)))).toEqual({ name: 'b' });
    stop();
  });

  it('lets the oldest large copies go past their bound, and keeps their small ones', () => {
    const half = { bytes: new Uint8Array(SENT_LARGE_BYTES / 2), type: 'image/png' as const };
    for (const n of [1, 2, 3]) {
      rememberSent(id(n), { name: '' });
      addPicture(id(n), { small: 's', width: 1, height: 1, large: half });
    }
    expect([1, 2, 3].map((n) => !!sentImage(idHex(id(n)))?.picture?.large)).toEqual([false, true, true]);
    expect(sentImage(idHex(id(1)))?.picture?.small).toBe('s');
  });
});
