// t-14235: the check of e2e-timeout.mjs itself, with its own page and no hub: a click that times out says whether the page answers and
// draws, a busy page and one that draws nothing read differently, the error goes on unchanged, and an expected miss says nothing.
//   PW_DIR=<dir with node_modules/playwright-core> [E2E_ENGINE=webkit] node scripts/e2e-timeout-check.mjs
import assert from 'node:assert/strict';
import { existsSync, rmSync } from 'node:fs';
import { createRequire } from 'node:module';
import { dirname, join } from 'node:path';
import { launch } from './e2e-engine.mjs';
import { tellTimeouts } from './e2e-timeout.mjs';

const pw = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const browser = await launch(pw, { executablePath: process.env.CHROME });
const said = [];
const log = console.log;
try {
  const page = await browser.newPage();
  tellTimeouts(page);
  page.setDefaultTimeout(6000);
  await page.setContent('<button id=a>A</button>');
  console.log = (line) => said.push(line);
  const click = async (selector, options) => {
    said.length = 0;
    const error = await page.locator(selector).click(options).then(() => undefined, (e) => e);
    return { error, line: said.join('\n') };
  };
  const fine = await click('#a');
  assert.deepEqual([fine.error, fine.line], [undefined, '']);
  const short = await click('#none', { timeout: 500 });
  assert.deepEqual([short.error?.name, short.line], ['TimeoutError', ''], 'an expected miss says nothing');

  const missing = await click('#none');
  assert.equal(missing.error?.name, 'TimeoutError');
  assert.match(missing.error.message, /waiting for locator/, 'the error is the one the browser tool gave');
  assert.match(missing.line, /^click timed out after 6\d{3} ms: the page answers \(.*\) and draws \(.*\); load .*; picture /);
  const picture = missing.line.split('; picture ')[1];
  assert.ok(existsSync(picture), picture);
  rmSync(dirname(picture), { recursive: true });

  await page.evaluate(() => { window.kept = window.requestAnimationFrame; window.requestAnimationFrame = () => 0; });
  const still = await click('#none');
  assert.match(still.line, /the page answers \(.*\) but draws no frame/);
  const other = still.line.split('; picture ')[1];
  if (other) rmSync(dirname(other), { recursive: true });
  await page.evaluate(() => { window.requestAnimationFrame = window.kept; });

  // Busy for longer than the click and the question after it; the evaluate itself answers first.
  await page.evaluate(() => { setTimeout(() => { const end = Date.now() + 12000; while (Date.now() < end); }, 50); });
  await new Promise((r) => setTimeout(r, 300));
  const busy = await click('#a');
  assert.equal(busy.error?.name, 'TimeoutError');
  assert.match(busy.line, /the page or its browser does not answer/);
} finally {
  console.log = log;
  await browser.close();
}
console.log('PASS: a click that times out says whether the page answered and drew.');
