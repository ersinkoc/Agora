import { describe, expect, it } from 'vitest';
import { KEY_ZOOM_STEP, keyZoom, zoomedDistance } from './cameraKeys';

const key = (name: string, modifiers: Partial<Record<'ctrlKey' | 'metaKey' | 'altKey', boolean>> = {}) =>
  ({ key: name, ctrlKey: false, metaKey: false, altKey: false, ...modifiers });

describe('the Office camera keys (t-6313 step 10)', () => {
  it('zooms in with + (or = on its key) and Page Up, out with − and Page Down', () => {
    for (const name of ['+', '=', 'PageUp']) expect(keyZoom(key(name))).toBe(1);
    for (const name of ['-', '_', 'PageDown']) expect(keyZoom(key(name))).toBe(-1);
  });

  it('leaves other keys, and the window\'s own chords, alone', () => {
    for (const name of ['ArrowUp', 'a', 'Enter', ' ']) expect(keyZoom(key(name))).toBeUndefined();
    expect(keyZoom(key('+', { ctrlKey: true }))).toBeUndefined();
    expect(keyZoom(key('-', { metaKey: true }))).toBeUndefined();
    expect(keyZoom(key('PageUp', { altKey: true }))).toBeUndefined();
  });

  it('moves a step at a time, and back the same way, within the limits', () => {
    expect(zoomedDistance(50, 1, 2.4, 260)).toBeCloseTo(50 * KEY_ZOOM_STEP);
    expect(zoomedDistance(zoomedDistance(50, 1, 2.4, 260), -1, 2.4, 260)).toBeCloseTo(50);
    expect(zoomedDistance(2.5, 1, 2.4, 260)).toBe(2.4);
    expect(zoomedDistance(250, -1, 2.4, 260)).toBe(260);
  });
});
