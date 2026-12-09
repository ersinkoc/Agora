// t-4667 (UI round 8, gap 6): on the phone a request's title is centred against its button at the end (open the agent, fold), and the
// agent's icon went with it: at 390 px "claude · amber wants to change a file" wrapped, and the icon sat beside the second line, "file".
// The icon stays on the title's first line, so the title wraps as text alone. jsdom lays nothing out; scripts/e2e-phone-frame.mjs and the
// round's shots check the drawing.
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';

const css = readFileSync('src/phone/phone.css', 'utf8').replace(/\r\n/g, '\n');
const rule = (selector: string): string => {
  const at = css.indexOf(`\n${selector} {`);
  expect(at, `${selector} has a rule of its own`).toBeGreaterThanOrEqual(0);
  return css.slice(at, css.indexOf('}', at));
};

describe("the phone's request title", () => {
  it('keeps the agent icon on the first line while the title stays centred on its end button', () => {
    expect(rule('.phone-req .approval-req__title')).toMatch(/align-items:\s*center/);
    expect(rule('.phone-req .approval-req__title > .kit-avatar')).toMatch(/align-self:\s*flex-start/);
  });
});
