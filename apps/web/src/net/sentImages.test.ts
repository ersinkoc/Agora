// ADR-0199 Amendment A (the window step): the window's own memory of the images it uploaded, by id.
import { beforeEach, describe, expect, it } from 'vitest';
import { SENT_IMAGES_MAX, forgetSent, idHex, rememberSent, sentImage } from './sentImages';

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
});
