import { PMREMGenerator, type WebGLRenderer } from 'three';
import { expect, it } from 'vitest';
import { ROOM_LIGHT, RoomLightGenerator } from './roomLight';

type Inner = { _setSize(size: number): void; _allocateTarget(): { width: number } };
const made = (Generator: typeof PMREMGenerator) => {
  const generator = new Generator({} as WebGLRenderer) as unknown as Inner;
  generator._setSize(ROOM_LIGHT);
  return generator._allocateTarget().width;
};

it('makes the light of the Office at its own size, which three itself does not', () => {
  expect(made(RoomLightGenerator)).toBe(ROOM_LIGHT);
  // Once three takes a smaller size by itself, this goes red: then `fromScene`'s own `size` does it, without the inner method.
  expect(made(PMREMGenerator)).toBe(256);
});
