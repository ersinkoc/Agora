// Browser check for t-6312: a project's 3D Office across several machines keeps moving while its agents work (not only the courtyard
// cat). Sets up 1 project across 3 machines, selects it in the Office filter and measures the canvas alone (the DOM tags over it
// hidden) in pairs of frames 0.5 s apart, twice in one run (t-12429):
//   1. every agent idle: the office goes still once its cat sleeps (t-6313 step 5), 4 pairs in a row with at most 2 changed
//      pixels each (software rendering leaves 1 or 2 now and then);
//   2. then two agents work and one needs the person, waited for in the page: the changed pixels of at most 8 pairs must add up
//      to MOVING; it stops at the pair that gets there, as a slow runner may need 20 s for one.
//      The first 4 pairs after the change are left out: a change of state is drawn once even if nothing moves afterwards.
// Before, it only measured the second part, and asked for a spread over 3 cells of a 4 × 4 grid. Nearly all that moves there is one
// thing, the needs-you light around one building, and it lies on a corner of that grid: about 15 of its pixels reached the third cell,
// and CI's run 50888369259 had none there. A working agent alone changes at most a few pixels at this size; its limbs are proven by
// avatar.test.ts ("provides limb pose animation when detail is false").
// What it guards is that the view changes while agents work. It does not single out the quiet mode's frame loop, as the canvas is
// drawn again on every fleet update too. E2E_RED=1 gives the agents no work: the run must fail.
//
//   PW_DIR=<dir with node_modules/playwright-core> AGORA_TEST_BINARY=<agora> node scripts/e2e-office-project-walk.mjs [outdir]
import { dirname, join } from 'node:path';
import { mkdirSync, writeFileSync } from 'node:fs';
import { startStack } from './browser-harness.mjs';
import { openOffice } from './e2e-frame.mjs';

const out = process.argv[2] ?? '';
if (out) mkdirSync(out, { recursive: true });

const stack = await startStack({
  viewport: { width: 1440, height: 900 },
  ...(process.env.AGORA_PERF_WEB ? { web: process.env.AGORA_PERF_WEB } : {}),
});
const { addNode, bin, errors, page, run, home, proj, origin } = stack;
const sleep = (ms) => new Promise((ok) => setTimeout(ok, ms));

try {
  const agentBin = join(dirname(bin), `agora-fake-agent${process.platform === 'win32' ? '.exe' : ''}`);
  for (const kind of ['codex', 'claude-code', 'wrongstack', 'opencode-acp']) {
    writeFileSync(join(home, 'manifests', `${kind}.toml`), [
      `kind = ${JSON.stringify(kind)}`,
      `display_name = ${JSON.stringify(kind)}`,
      'version = "1"',
      'min_engine = 1',
      '[adapter]',
      `command = ${JSON.stringify([agentBin, '--adapter'])}`,
      '',
    ].join('\n'));
  }

  const studio = await addNode({ id: 'studio', project: proj, hostname: 'Studio' });
  const render = await addNode({ id: 'render', project: proj, hostname: 'Render' });
  const start = (nodeRun, kind) => (nodeRun(['agent', 'start', kind, '--cwd', proj]).match(/agent-\d+/) ?? [])[0];
  const say = (nodeRun, id, text) => { try { nodeRun(['agent', 'prompt', id, text]); } catch { /* ok */ } };

  const laptopWork = start(run, 'codex');
  start(run, 'claude-code'); // idle
  const studioNeed = start(studio.run, 'wrongstack');
  const studioDone = start(studio.run, 'opencode-acp');
  const renderWork = start(render.run, 'claude-code');
  start(render.run, 'codex'); // idle

  await page.emulateMedia({ colorScheme: 'dark' });
  await page.goto(`${origin}/#/`);
  await openOffice(page);
  await page.locator('.office-project-filter select').waitFor();
  const projectOption = await page.locator('.office-project-filter select option').nth(1).getAttribute('value');
  if (!projectOption) throw new Error('expected a project option in .office-project-filter');
  await page.locator('.office-project-filter select').selectOption(projectOption);
  await page.waitForTimeout(1000);

  const buildings = await page.locator('.office-building-tag').count();
  if (buildings !== 3) throw new Error(`expected 3 machine buildings in project view, got ${buildings}`);

  // The canvas alone: the tags and notes over it (DOM, with their own pulse) are hidden while it is measured.
  await page.addStyleTag({ content: '.office-labels { visibility: hidden !important; }' });
  const canvas = page.locator('.office-viewport canvas');
  await canvas.waitFor();
  const box = await canvas.boundingBox();
  if (!box || box.width < 200 || box.height < 200) throw new Error('canvas missing or too small');

  // Changed pixels (every second one each way) between two frames.
  const compare = (b64a, b64b) => page.evaluate(async ([pa, pb]) => {
    const load = (src) => new Promise((resolve, reject) => {
      const img = new Image();
      img.onload = () => resolve(img);
      img.onerror = reject;
      img.src = `data:image/png;base64,${src}`;
    });
    const [ia, ib] = await Promise.all([load(pa), load(pb)]);
    const w = ia.width, h = ia.height;
    const ca = document.createElement('canvas'); ca.width = w; ca.height = h;
    const cb = document.createElement('canvas'); cb.width = w; cb.height = h;
    const xa = ca.getContext('2d'); xa.drawImage(ia, 0, 0);
    const xb = cb.getContext('2d'); xb.drawImage(ib, 0, 0);
    const da = xa.getImageData(0, 0, w, h).data;
    const db = xb.getImageData(0, 0, w, h).data;
    let changed = 0;
    for (let y = 0; y < h; y += 2) {
      for (let x = 0; x < w; x += 2) {
        const i = (y * w + x) * 4;
        if (Math.abs(da[i] - db[i]) + Math.abs(da[i + 1] - db[i + 1]) + Math.abs(da[i + 2] - db[i + 2]) > 24) changed++;
      }
    }
    return changed;
  }, [b64a, b64b]);

  const PAIRS = 8, GAP_MS = 500, MOVING = 100, STILL_PAIRS = 4, STILL_PX = 2, STILL_WITHIN_MS = 240000, SETTLE_PAIRS = 4;
  const times = [];
  const pair = async () => {
    const from = Date.now();
    const a = await canvas.screenshot();
    await page.waitForTimeout(GAP_MS);
    const b = await canvas.screenshot();
    const n = await compare(a.toString('base64'), b.toString('base64'));
    times.push(Date.now() - from);
    return n;
  };

  // 1. No agent works: the office goes still once its cat sleeps.
  const opened = Date.now();
  const before = [];
  while (before.length < STILL_PAIRS || before.slice(-STILL_PAIRS).some((n) => n > STILL_PX)) {
    if (Date.now() - opened > STILL_WITHIN_MS) throw new Error(`the office with idle agents did not go still in ${STILL_WITHIN_MS / 1000} s: ${before.join(' ')}`);
    before.push(await pair());
  }
  console.log(`idle agents: still after ${Math.round((Date.now() - opened) / 1000)} s (${before.join(' ')})`);

  // 2. The agents get their work, and the window shows it. E2E_RED=1 gives them none, which must fail.
  if (!process.env.E2E_RED) {
    say(run, laptopWork, 'hold:Running the test suite');
    say(studio.run, studioNeed, 'ask');
    say(studio.run, studioDone, 'done');
    say(render.run, renderWork, 'hold:Building release artifacts');
    await page.waitForFunction(() => document.querySelector('.office-campus-summary')?.textContent.includes('2 working')
      && document.querySelector('.office-overview [data-state="needs-you"]'), null, { timeout: 30000 });
  }
  // The change of state itself is drawn once (a building's light, an agent's way to its desk) and does not count: what follows does.
  const settling = [];
  for (let k = 0; k < SETTLE_PAIRS; k++) settling.push(await pair());
  const pairs = [];
  let changed = 0;
  while (pairs.length < PAIRS && changed < MOVING) { pairs.push(await pair()); changed += pairs[pairs.length - 1]; }
  console.log(`multi-machine project walk: ${buildings} buildings, ${changed} sampled pixels changed in ${pairs.length} pairs (${pairs.join(' ')}), after ${settling.join(' ')} while the states changed; ${(times.reduce((sum, n) => sum + n, 0) / times.length / 1000).toFixed(1)} s a pair, ${Math.round((Date.now() - opened) / 1000)} s in all`);
  if (changed < MOVING) throw new Error(`the view stays still while agents work: changed=${changed} (at least ${MOVING})`);
  await page.addStyleTag({ content: '.office-labels { visibility: visible !important; }' });

  if (out) {
    for (const [label, vp] of [['desktop', { width: 1440, height: 900 }], ['phone', { width: 390, height: 844 }]]) {
      await page.setViewportSize(vp);
      if (label === 'phone') {
        await page.goto(`${origin}/#/office`);
        await page.locator('.office-project-filter select').waitFor();
        await page.locator('.office-project-filter select').selectOption(projectOption);
      }
      for (const scheme of ['dark', 'light']) {
        await page.emulateMedia({ colorScheme: scheme });
        await page.waitForTimeout(400);
        await page.screenshot({ path: join(out, `office-project-walk-${label}-${scheme}.png`) });
      }
    }
  }

  if (errors.length) throw new Error(`page errors: ${errors.join('; ')}`);
  console.log('PASS e2e-office-project-walk');
} finally {
  await stack.close();
}
