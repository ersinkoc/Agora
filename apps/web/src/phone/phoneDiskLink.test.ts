import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';

// The phone window's disk warning (ADR-0136, DiskAlertsBlock under `.phone-notice`) names each machine as a link to its page. On a phone
// that link is a control a finger presses, so it keeps the phone's 44 px target (--tap) in both directions, as every other phone control:
// as plain inline text it was 42 × 19 px (e2e-phone measures the real box; jsdom draws nothing, so this reads the rule).
describe('the phone disk warning', () => {
  it("gives its machine link the phone's touch target", () => {
    const css = readFileSync(join(__dirname, 'phone.css'), 'utf8').replace(/\/\*[\s\S]*?\*\//g, '');
    const rule = /(?:^|\n)([^{}\n]*\[data-disk-alerts\][^{}]*)\{([^}]*)\}/.exec(css);
    expect(rule?.[1]).toContain('.phone');
    // t-4269: Home's one-line disk warning (DiskAlertsLine) names its machines as links too.
    expect(rule?.[1]).toContain('.phone [data-disk-line] a.link');
    expect(rule?.[1]).toContain('a.link');
    const body = rule?.[2] ?? '';
    expect(body).toContain('min-height: var(--tap)');
    expect(body).toContain('min-width: var(--tap)');
    expect(body).toMatch(/display: inline-flex/);
  });
});
