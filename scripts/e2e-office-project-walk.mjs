// Browser check for t-6312: a project's 3D Office across several machines keeps moving while its agents work (not only the courtyard
// cat). Sets up 1 project across 3 machines with agents in working, needs-you, finished, and idle states, selects the project in the
// Office filter, and measures the canvas alone (the DOM tags over it hidden) in 8 pairs of frames 0.5 s apart: the changed pixels
// must add up past MOVING and spread over at least SPREAD cells of a 4 × 4 grid. t-12195: one pair 2.5 s apart, tags included, read
// 12–107 on main against a bar of 80, as the tags' pulse and the floor's light lines met it in step or not; with every agent idle the
// office goes still (t-6313 step 5) and the 8 pairs add up to about 80 in 1 cell; with working agents 358–644 in 4–5 cells
// (Chromium headless on blackview and gmktec, and 361 at the least beside 16 busy CPU loops), so MOVING is 200: 2.5 times the still
// office, under the least moving one seen. What it guards is that the view changes while agents work; it does not single out the
// quiet mode's frame loop, as the canvas is drawn again on every fleet update too (with `stirring` forced false it stays green).
// The robots' limbs at campus distance are proven by avatar.test.ts ("provides limb pose animation when detail is false"): at this
// size they are a few pixels, below what the floor's own light changes.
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

  await sleep(2000);
  say(run, laptopWork, 'hold:Running the test suite');
  say(studio.run, studioNeed, 'ask');
  say(studio.run, studioDone, 'done');
  say(render.run, renderWork, 'hold:Building release artifacts');
  await sleep(2500);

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

  // Changed pixels (every second one each way) between two frames, and the cells of a 4 × 4 grid they fall in.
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
    const regions = [];
    let changed = 0;
    for (let y = 0; y < h; y += 2) {
      for (let x = 0; x < w; x += 2) {
        const i = (y * w + x) * 4;
        if (Math.abs(da[i] - db[i]) + Math.abs(da[i + 1] - db[i + 1]) + Math.abs(da[i + 2] - db[i + 2]) > 24) {
          changed++;
          regions.push(`${Math.floor((x * 4) / w)}:${Math.floor((y * 4) / h)}`);
        }
      }
    }
    return { changed, regions: [...new Set(regions)] };
  }, [b64a, b64b]);

  const PAIRS = 8, GAP_MS = 500, MOVING = 200, SPREAD = 3;
  let changed = 0;
  const cells = new Set();
  const pairs = [];
  for (let k = 0; k < PAIRS; k++) {
    const a = await canvas.screenshot();
    await page.waitForTimeout(GAP_MS);
    const b = await canvas.screenshot();
    const d = await compare(a.toString('base64'), b.toString('base64'));
    changed += d.changed;
    d.regions.forEach((r) => cells.add(r));
    pairs.push(d.changed);
  }

  console.log(`multi-machine project walk: ${buildings} buildings, ${changed} sampled pixels changed in ${PAIRS} pairs (${pairs.join(' ')}) across ${cells.size} grid cells`);
  if (changed < MOVING || cells.size < SPREAD) {
    throw new Error(`insufficient animation in multi-machine project view: changed=${changed} (at least ${MOVING}), cells=${[...cells].join(',')} (at least ${SPREAD})`);
  }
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
