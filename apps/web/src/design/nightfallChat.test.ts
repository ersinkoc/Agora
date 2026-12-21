// ADR-0024 Amendment D decision 8, slice N5: Nightfall's chat. One 760 px column, the chat's boxes and the person's bubble without a
// line, round session chips and a round Send on the brand gradient; a flat window (Classic, High contrast), more contrast and the phone
// keep today's chat exactly. These rules are what hold that; the gallery's baselines only show it.
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';

const css = readFileSync('src/design/app.css', 'utf8').replace(/\r\n/g, '\n');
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
    expect(css).toContain(":root[data-layout='flat'] .chat-send:not(:disabled), .phone .chat-send:not(:disabled) { background: var(--accent); color: var(--on-accent); }");
  });

  it('brings the lines back for more contrast', () => {
    expect(contrast).toContain('--edge: var(--border);');
    expect(contrast).toContain('--personentry-edge: var(--line-accent);');
  });

  it("leaves the phone's chat to N7", () => {
    expect(rule('.phone')).toBe(' --chat-edge: var(--border); --personentry-edge: var(--line-accent); --chat-stack-gap: var(--space-2); ');
    expect(css).toContain(":root:not([data-layout='flat']) .session-chip:not(.phone *) { border-radius: var(--radius-full); }");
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
    expect(readFileSync('src/components/SessionBar.tsx', 'utf8').match(/session-chip rounded-s /g)?.length).toBe(6);
  });
});
