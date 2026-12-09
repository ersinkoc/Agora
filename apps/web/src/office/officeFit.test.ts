// t-4242 (UI round 3, R3-5): on 0.3.60 at 1200–1280 px the Office drew text over text. A building tag's project chips ran past its text
// column into the tally ("login-fix 1" over "2 working"): the chip row sized to its chips, which never shrank. A "Just now" row's names
// ran over the arrow ("c… · amber wr… · rose"): a name could shrink below its head's floor plus its tail, and its tail spilled out.
// jsdom lays nothing out, so this reads the rules that keep both in their boxes; scripts/e2e-office-fit.mjs measures them in a browser
// (1000–1920 px, both themes).
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';

const css = readFileSync('src/office/office.css', 'utf8').replace(/\r\n/g, '\n');
const rule = (selector: string): string => {
  const at = css.indexOf(`\n${selector} {`);
  expect(at, `${selector} has a rule of its own`).toBeGreaterThanOrEqual(0);
  return css.slice(at, css.indexOf('}', at));
};

describe('the Office keeps its text in its boxes (R3-5)', () => {
  it('keeps a building tag\'s project chips inside its text column, a chip that does not fit going to the next line', () => {
    const chips = rule('.office-project-chips');
    expect(chips).toMatch(/flex-wrap:\s*wrap/);
    expect(chips).toMatch(/max-width:\s*min\(13rem,\s*100%\)/);
    const chip = rule('.office-project-chip');
    expect(chip).toMatch(/flex:\s*0 1 auto/);
    expect(chip).toMatch(/min-width:\s*0/);
    expect(chip).toMatch(/max-width:\s*min\(7\.5rem,\s*100%\)/);
  });

  // t-4362 (round 3 close audit, gap 8): the colour word is never cut; where both names do not fit, "→ receiver" takes a second line.
  it('clips a "Just now" name to its own box, only the head giving way, never the colour word or the arrow', () => {
    expect(rule('.office-route-name')).toMatch(/overflow:\s*hidden/);
    expect(rule('.office-route-head')).toMatch(/flex:\s*0 100 auto/);
    const tail = rule('.office-route-tail');
    expect(tail).toMatch(/flex:\s*none/);
    expect(tail).not.toMatch(/text-overflow/);
    expect(rule('.office-route-arrow')).toMatch(/flex:\s*none/);
    expect(rule('.office-route-names:has(.office-route-to)')).toMatch(/flex-wrap:\s*wrap/);
  });

  // t-4667 (UI round 8, gap 5): an offline building's tag was drawn at 80 % of the surface, so the model showed through its words and its
  // dashed top edge was lost under the next tag's shadow. It is opaque like every tag; dashed edge and muted words say offline.
  it('draws an offline building\'s tag opaque, its dashed edge and muted words saying offline', () => {
    const offline = rule(".office-building-tag[data-online='false']");
    expect(offline).not.toMatch(/background:[^;]*(transparent|color-mix)/);
    expect(offline).toMatch(/border-style:\s*dashed/);
    expect(offline).toMatch(/color:\s*var\(--text-muted\)/);
  });
});
