// t-4097's follow-up: under the old frame a narrow pane's tab in front kept only its colour word, about 33 px of "codex · teal", under
// the 48 px a name needs (scripts/e2e-explorer-no-bars.mjs). A tab's name keeps its colour word and never less than 3rem, unless the
// whole name is shorter than that (no empty room beside a short name).
import { describe, expect, it } from 'vitest';
import { keptNameWidth } from './Workspace';

describe('a tab\'s name floor (t-4239, t-4097 follow-up)', () => {
  it('keeps the colour word, at least 3rem, never more than the whole name', () => {
    expect(keptNameWidth('codex · teal')).toBe('min(12.5ch, max(4.5ch, 3rem))');
    expect(keptNameWidth('claude · amber')).toBe('min(14.5ch, max(5.5ch, 3rem))');
    expect(keptNameWidth('Changes · claude · turquoise')).toBe('min(28.5ch, max(9.5ch, 3rem))');
    expect(keptNameWidth('a · b')).toBe('min(5.5ch, max(1.5ch, 3rem))');
  });
});
