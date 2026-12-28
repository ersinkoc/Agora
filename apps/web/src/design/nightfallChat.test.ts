// ADR-0024 Amendment D decision 8, slice N5: Nightfall's chat. One 760 px column, the chat's boxes and the person's bubble without a
// line, round session chips and a round Send on the brand gradient, on the phone too since N7b; a flat window (Classic, High contrast)
// and more contrast keep today's chat exactly. These rules are what hold that; the gallery's baselines only show it.
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { readStyles } from './readStyles';

const css = readStyles();
const rule = (selector: string) => {
  const at = css.indexOf(`\n${selector} {`);
  expect(at, selector).toBeGreaterThan(-1);
  const body = css.slice(at + selector.length + 3);
  return body.slice(0, body.indexOf('}'));
};
const nightfall = rule(':root, [data-theme]');
const flat = rule(":root[data-layout='flat'], :root[data-layout='flat'] [data-theme]");
const contrast = (() => {
  const at = css.indexOf('@media (prefers-contrast: more), (forced-colors: active) {\n  :root, [data-theme] {');
  expect(at).toBeGreaterThan(-1);
  const body = css.slice(at);
  return body.slice(0, body.indexOf('}'));
})();

describe("Nightfall's chat", () => {
  it('draws the chat on one 760 px column without lines, the composer stack a step apart', () => {
    expect(nightfall).toContain('--chat-column: 47.5rem;');
    expect(nightfall).toContain('--chat-edge: var(--edge);');
    expect(nightfall).toContain('--personentry-edge: transparent;');
    expect(nightfall).toContain('--chat-stack-gap: var(--space-3);');
    // A theme's own "person entries line" still wins over the Nightfall default, in the chat and in the theme editor's preview.
    expect(css).toContain('--color-personentry-line: var(--person-entries-line, var(--personentry-edge));');
  });

  it("keeps a flat window's chat as it was", () => {
    expect(flat).toContain('--edge: var(--border);');
    expect(flat).toContain('--chat-column: 60rem;');
    expect(flat).toContain('--personentry-edge: var(--line-accent);');
    expect(flat).toContain('--chat-stack-gap: var(--space-2);');
    expect(css).toContain(":root[data-layout='flat'] .chat-send:not(:disabled) { background: var(--accent); color: var(--on-accent); }");
  });

  it('brings the lines back for more contrast', () => {
    expect(contrast).toContain('--edge: var(--border);');
    expect(contrast).toContain('--personentry-edge: var(--line-accent);');
  });

  it("gives the phone the same chat (N7b)", () => {
    expect(css).not.toMatch(/\.phone\s*\{[^}]*--chat-edge/);
    expect(css).toContain(":root:not([data-layout='flat']) .session-chip { border-radius: var(--radius-full); }");
  });

  it('sends on the brand gradient, and a disabled Send is plain', () => {
    expect(rule('.chat-send')).toContain('background: linear-gradient(135deg, var(--brand-from), var(--brand-to)); color: var(--on-brand);');
    expect(rule('.chat-send:disabled')).toContain('background: var(--surface-2); color: var(--text-muted);');
  });

  it('puts the log and the composer on the column token, not a width of their own', () => {
    for (const file of ['src/components/ChatEntry.tsx', 'src/components/PromptBox.tsx']) {
      const src = readFileSync(file, 'utf8');
      expect(src, file).not.toContain('max-w-240');
      expect(src, file).toContain('max-w-(--chat-column)');
    }
    const prompt = readFileSync('src/components/PromptBox.tsx', 'utf8');
    expect(prompt).toContain('chat-send');
    expect(prompt).toContain('gap-(--chat-stack-gap)');
    // Every place that draws one: the row's chip, the narrow one, what it was started with, and the read-only ones (t-14151).
    expect(readFileSync('src/components/SessionBar.tsx', 'utf8').match(/session-chip rounded-s /g)?.length).toBe(5);
  });
});
