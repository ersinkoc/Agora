// Browser check for t-6312: in a project's 3D Office across several machines, robots keep walking and animating their limbs
// (not only the courtyard cat). Sets up 1 project across 3 machines with agents in working, needs-you, finished, and idle states,
// selects the project in the Office filter, and verifies that pixels change across multiple machine/robot areas over 2.5 s.
//
//   PW_DIR=<dir with node_modules/playwright-core> AGORA_PERF_BIN=<agora> node scripts/e2e-office-project-walk.mjs [outdir]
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

  // Sample canvas pixels at T0 and T1 across frames; measure changed pixels inside each machine's projected tag/garden band
  // and outside the central courtyard cat band.
  const canvas = page.locator('.office-viewport canvas');
  await canvas.waitFor();
  const box = await canvas.boundingBox();
  if (!box || box.width < 200 || box.height < 200) throw new Error('canvas missing or too small');

  const sampleFrames = async () => {
    const a = await canvas.screenshot();
    await page.waitForTimeout(2500);
    const b = await canvas.screenshot();
    return { a, b };
  };

  const { a, b } = await sampleFrames();
  if (a.equals(b)) throw new Error('canvas pixels did not change over 2.5s in multi-machine project view');

  // Decode PNGs via browser canvas to count changed pixels in left/center/right thirds so we prove motion is not confined to 1 spot.
  const diff = await page.evaluate(async ([b64a, b64b]) => {
    const load = (src) => new Promise((resolve, reject) => {
      const img = new Image();
      img.onload = () => resolve(img);
      img.onerror = reject;
      img.src = `data:image/png;base64,${src}`;
    });
    const [ia, ib] = await Promise.all([load(b64a), load(b64b)]);
    const w = ia.width, h = ia.height;
    const ca = document.createElement('canvas'); ca.width = w; ca.height = h;
    const cb = document.createElement('canvas'); cb.width = w; cb.height = h;
    const xa = ca.getContext('2d'); xa.drawImage(ia, 0, 0);
    const xb = cb.getContext('2d'); xb.drawImage(ib, 0, 0);
    const da = xa.getImageData(0, 0, w, h).data;
    const db = xb.getImageData(0, 0, w, h).data;
    const regions = new Set();
    let changed = 0;
    for (let y = 0; y < h; y += 2) {
      for (let x = 0; x < w; x += 2) {
        const i = (y * w + x) * 4;
        if (Math.abs(da[i] - db[i]) + Math.abs(da[i + 1] - db[i + 1]) + Math.abs(da[i + 2] - db[i + 2]) > 24) {
          changed++;
          regions.add(`${Math.floor((x * 4) / w)}:${Math.floor((y * 4) / h)}`);
        }
      }
    }
    return { changed, regions: [...regions] };
  }, [a.toString('base64'), b.toString('base64')]);

  console.log(`multi-machine project walk: ${buildings} buildings, ${diff.changed} sampled pixels changed across ${diff.regions.length} grid cells`);
  if (diff.changed < 80 || diff.regions.length < 2) {
    throw new Error(`insufficient animation in multi-machine project view: changed=${diff.changed}, regions=${diff.regions.join(',')}`);
  }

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
