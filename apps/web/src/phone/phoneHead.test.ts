// The phone agent screen's top bar keeps the agent's name (the 0.3.91 Nightfall pass): at 390 px a "Runs inside" chip and Next left the
// name no room and pushed the bar past the screen. These rules are what hold it; the probe's widths and the shots show it.
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';

const css = readFileSync('src/phone/phone.css', 'utf8').replace(/\r\n/g, '\n');

describe("the phone agent screen's top bar", () => {
  it("lets the chips beside it give way first: Runs inside to its icon, Asks less with its word cut", () => {
    expect(css).toContain('.phone__top [data-runs-inside] > span[aria-hidden] { display: none; }');
    expect(css).toContain('.phone__top [data-asks-less] { flex: 0 1 auto; min-width: 0; }');
    expect(css).toContain('.phone__top [data-asks-less] > span[aria-hidden] { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }');
  });

  it("never clips a chip's own box, so what it draws outside itself stays whole", () => {
    for (const line of css.split('\n').filter((l) => l.startsWith('.phone__top [data-') && l.includes('overflow: hidden'))) {
      expect(line, line).toMatch(/> span\[aria-hidden\]/);
    }
  });
});
