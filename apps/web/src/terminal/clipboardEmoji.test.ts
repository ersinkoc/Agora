import { describe, expect, it } from 'vitest';
import { inEmojiSequence } from './clipboard';

describe('emoji sequence boundary', () => {
  it('keeps a joiner after a real skin-toned emoji', () => {
    expect(inEmojiSequence([0x1f469, 0x1f3fd, 0x200d, 0x1f4bb], 2)).toBe(true);
  });

  it('refuses a joiner after a letter', () => {
    expect(inEmojiSequence([0x61, 0x200d, 0x1f4bb], 1)).toBe(false);
  });

  it('refuses a joiner after a bare skin tone', () => {
    expect(inEmojiSequence([0x1f3fd, 0x200d, 0x1f4bb], 1)).toBe(false);
  });
});
