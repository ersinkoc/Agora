// Real-DOM check for the 3D Office's tags and rows (t-4242, UI round 3, R3-5). On 0.3.60 at 1200–1280 px a building's tag drew its
// project chips over its tally ("login-fix 1" over "2 working"), and a "Just now" row about a message drew its names over the arrow
// ("c… · amber wr… · rose"). The Office is drawn on the window's own demo page (#/demo), the place chosen as the shell keeps it, at
// 1000, 1200, 1280, 1440 and 1920 px, dark and light. Checks:
//   1. In every building tag the project chips lie inside the tag's text column: none reaches into the tally, none past the tag.
//   2. In every "Just now" route (sender → receiver) the names and the arrow do not overlap, and none passes the row's text column.
//   3. (t-4340) No two tags of the floor (buildings, desks, the "+N", the needs-you chip) lie over each other or touch (4 px clear).
//   4. (t-4362, round 3 close audit gap 8) In every "Just now" route each name's colour word ("· amber") is shown whole: the kind
//      before it is what gives way (at 1280 px with both sidebars it read "c… · a… → wr… · ro…").
//   5. (t-16954) The 3D view draws without a shader error of three.js: with one the page still works, its tags and rows too, on a scene
//      without its light or colours, and no other check sees it.
//
//   cd apps/web && npm ci && npm run gen
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/e2e-office-fit.mjs
//   E2E_ENGINE=webkit PW_DIR=… node scripts/e2e-office-fit.mjs                      # the desktop app's engine
//   AGORA_SCREENSHOTS=docs/ux/screens PW_DIR=… node scripts/e2e-office-fit.mjs      # also writes office-fit-{1200,1280,1440}-{dark,light}.png
//
// Runs the web app's own private Vite build on a free port (no files are added to apps/web).
import { createRequire } from 'node:module';
import { join, resolve } from 'node:path';
import { mkdirSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { launch } from './e2e-engine.mjs';
import { watchNetwork } from './e2e-network.mjs';
import { serveBuild } from './vite-server.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
const pw = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
const shots = process.env.AGORA_SCREENSHOTS ? resolve(root, process.env.AGORA_SCREENSHOTS) : '';
if (shots) mkdirSync(shots, { recursive: true });

const server = await serveBuild({ demoRoutes: true });
const { port } = server;
const browser = await launch(pw, { executablePath: exe, args: ['--no-sandbox'] });
const failures = [];
const fail = (msg) => { failures.push(msg); console.log(`FAIL ${msg}`); };
const net = watchNetwork(browser);
// What three.js says on the console when a shader does not compile or a program does not link; its first line names the material.
const shaderErrors = (page) => {
  const said = [];
  page.on('console', (m) => { if (m.type() === 'error' && /THREE\.WebGL|Shader Error|INVALID_OPERATION/.test(m.text())) said.push(m.text().replace(/\s+/g, ' ').slice(0, 240)); });
  return said;
};
const tally = { count: () => failures.length, reset: (n) => { failures.length = n; } };

// Rectangles in CSS pixels; "inside" allows half a pixel for rounding.
const MEASURE = () => {
  const r = (e) => e.getBoundingClientRect();
  const over = (a, b) => Math.min(a.right, b.right) - Math.max(a.left, b.left) > 0.5 && Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top) > 0.5;
  const shown = (e) => { const b = r(e); return b.width > 0 && b.height > 0 && getComputedStyle(e).visibility !== 'hidden'; };
  const out = { tags: 0, chips: 0, routes: 0, problems: [] };
  // The scene can change from daylight to night behind the controls. Require
  // a solid ground and 4.5:1 text in either theme. Canvas resolves CSS Color 4.
  const pixel = document.createElement('canvas').getContext('2d', { willReadFrequently: true });
  const rgba = color => {
    pixel.clearRect(0, 0, 1, 1);
    pixel.fillStyle = color;
    pixel.fillRect(0, 0, 1, 1);
    return pixel.getImageData(0, 0, 1, 1).data;
  };
  const linear = n => n <= 0.04045 ? n / 12.92 : ((n + 0.055) / 1.055) ** 2.4;
  const luminance = ([r, g, b]) => 0.2126 * linear(r / 255) + 0.7152 * linear(g / 255) + 0.0722 * linear(b / 255);
  const controls = [...document.querySelectorAll('.office-actions button, .office-label-mode, .office-panel-show')].filter(shown);
  if (!controls.some(el => el.matches('button'))) out.problems.push('no visible scene buttons');
  for (const el of controls) {
    const { color, backgroundColor } = getComputedStyle(el);
    const bg = rgba(backgroundColor);
    const a = luminance(rgba(color)), b = luminance(bg);
    const ratio = (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
    if (bg[3] !== 255 || ratio < 4.5) out.problems.push(`scene control "${el.innerText.trim()}" needs opaque contrast: ${color} on ${backgroundColor}`);
  }
  for (const tag of document.querySelectorAll('.office-building-tag')) {
    if (!shown(tag)) continue;
    out.tags += 1;
    const name = tag.querySelector('.office-tag-name')?.textContent ?? '?';
    const body = tag.querySelector('.office-building-body');
    const tally = tag.querySelector('.office-tally');
    for (const chip of tag.querySelectorAll('.office-project-chip, .office-project-more')) {
      if (!shown(chip)) continue;
      out.chips += 1;
      const c = r(chip);
      if (tally && shown(tally) && over(c, r(tally))) out.problems.push(`${name}: chip "${chip.textContent}" lies over the tally`);
      if (body && c.right > r(body).right + 0.5) out.problems.push(`${name}: chip "${chip.textContent}" passes the text column by ${Math.round(c.right - r(body).right)} px`);
      if (c.right > r(tag).right + 0.5) out.problems.push(`${name}: chip "${chip.textContent}" passes the tag`);
    }
  }
  for (const names of document.querySelectorAll('.office-route-names')) {
    if (!shown(names)) continue;
    out.routes += 1;
    const parts = [...names.querySelectorAll('.office-route-head, .office-route-tail, .office-route-arrow')].filter(shown);
    const text = names.closest('[title]')?.getAttribute('title') ?? names.textContent;
    for (let i = 0; i < parts.length; i++) for (let j = i + 1; j < parts.length; j++) {
      if (over(r(parts[i]), r(parts[j]))) out.problems.push(`route "${text}": "${parts[i].textContent}" lies over "${parts[j].textContent}"`);
    }
    const column = names.parentElement?.parentElement;
    if (column) for (const p of parts) if (r(p).right > r(column).right + 0.5) out.problems.push(`route "${text}": "${p.textContent}" passes its row`);
    for (const tail of names.querySelectorAll('.office-route-tail')) {
      if (tail.scrollWidth > tail.clientWidth + 0.5) out.problems.push(`route "${text}": its colour word "${tail.textContent}" is cut (${tail.clientWidth}/${tail.scrollWidth} px)`);
    }
  }
  // 3. (t-4340) No two tags of the floor lie over each other or touch: at least 4 px clear between any two (stacked 2 px apart, an
  //    offline tag, which has no border, read as lying under the one above it).
  const tags = [...document.querySelectorAll('.office-tag')].filter(shown);
  out.all = tags.length;
  const label = (e) => (e.querySelector('.office-tag-name')?.textContent ?? e.textContent ?? '?').replace(/\s+/g, ' ').trim().slice(0, 30);
  const near = (a, b) => Math.min(a.right, b.right) - Math.max(a.left, b.left) > -4 && Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top) > -4;
  for (let i = 0; i < tags.length; i++) for (let j = i + 1; j < tags.length; j++) {
    if (near(r(tags[i]), r(tags[j]))) out.problems.push(`tag "${label(tags[i])}" lies over or touches tag "${label(tags[j])}"`);
  }
  return out;
};

try {
  for (const scheme of ['dark', 'light']) {
    for (const width of [1000, 1200, 1280, 1440, 1920]) await net.part(`${scheme} ${width}`, async () => {
      const ctx = await browser.newContext({ viewport: { width, height: 900 }, colorScheme: scheme });
      const page = await ctx.newPage();
      const said = shaderErrors(page);
      await page.goto(`http://127.0.0.1:${port}/#/demo`);
      await page.evaluate(() => {
        localStorage.setItem('agora.shell', 'on');
        localStorage.setItem('agora.shell.place', 'office');
        localStorage.setItem('agora.attention.mode', 'off');
        // t-5498: the Office's panel starts folded where the stage is narrow; its rail (Just now) is what is measured.
        localStorage.setItem('agora.office.panel', 'open');
        // t-5495: a building tag's project chips are drawn with the whole tag (Labels: Full), not the compact default.
        localStorage.setItem('agora.office.mapLabels', 'full');
      });
      await page.reload();
      await page.locator('.office-building-tag').first().waitFor({ timeout: 30000 });
      await page.locator('.office-route-names').first().waitFor({ timeout: 30000 });
      await page.waitForTimeout(1500);
      const m = await page.evaluate(MEASURE);
      console.log(`${scheme} ${width}: ${m.tags} building tags (${m.all} in all), ${m.chips} chips, ${m.routes} routes, ${m.problems.length} problems`);
      if (!m.tags || !m.chips || !m.routes) fail(`${scheme} ${width}: nothing to measure (${JSON.stringify(m)})`);
      for (const p of m.problems) fail(`${scheme} ${width}: ${p}`);
      if (!await page.locator('.office-stage canvas').first().isVisible()) fail(`${scheme} ${width}: no 3D view to look at`);
      for (const line of new Set(said)) fail(`${scheme} ${width}: ${line}`);
      if (shots && (width === 1200 || width === 1280 || width === 1440)) await page.screenshot({ path: join(shots, `office-fit-${width}-${scheme}.png`) });
      // Measure with a long machine name after the ordinary pictures. Both the tally and the floor count must stay visible.
      if (width === 1440) {
        const problems = await page.evaluate(() => {
          const issues = [];
          for (const selector of ['.office-building-body .office-tag-name', 'button.office-project-floor > span:first-of-type']) {
            const label = [...document.querySelectorAll(selector)].find(e => e.offsetWidth);
            if (!label) { issues.push('no visible ' + selector); continue; }
            const text = label.textContent;
            if (!label.closest('button').title.includes(text)) issues.push(selector + ' lacks its full name');
            label.textContent = 'x'.repeat(200);
            const parent = label.closest('.office-building-body, .office-project-floors');
            if (parent.scrollWidth > parent.clientWidth + 1) issues.push(selector + ' overflows its column');
            label.textContent = text;
          }
          return issues;
        });
        for (const issue of problems) fail(`${scheme} ${width}: ${issue}`);
      }
      await ctx.close();
    }, tally);
  }
  // A phone keeps search and both filters in one row. At 150% the lens used to consume
  // the input and the first visible building tags lost both their name and last count.
  await net.part('Office on a narrow phone with large text', async () => {
    const ctx = await browser.newContext({ viewport: { width: 320, height: 720 }, locale: 'tr', hasTouch: true, reducedMotion: 'reduce' });
    try {
      const page = await ctx.newPage();
      await page.goto(`http://127.0.0.1:${port}/?office-fleet=m5#/office`);
      const search = page.locator('.office-find [type=search]');
      await search.waitFor();
      await page.evaluate(async () => {
        document.documentElement.style.setProperty('--text-scale', '1.5', 'important');
        await document.fonts.ready;
      });
      const room = await search.evaluate(input => {
        const bar = input.closest('.office-find');
        const row = [...bar.children].map(el => el.getBoundingClientRect());
        const font = getComputedStyle(input);
        return { width: input.clientWidth - parseFloat(font.paddingLeft) - parseFloat(font.paddingRight),
          aligned: row.every(r => r.top < row[0].bottom && r.bottom > row[0].top && r.right <= innerWidth) };
      });
      if (room.width < 60 || !room.aligned) fail('Office phone search: ' + JSON.stringify(room));
      await page.locator('[data-office-views] [role=radio]').first().click();
      await page.locator('.office-building-tag:visible').first().waitFor();
      await page.waitForTimeout(1000);
      const issues = await page.evaluate(() => {
        const problems = [];
        const summary = document.querySelector('.office-summary-toggle > span');
        if (!summary || summary.scrollWidth > summary.clientWidth + 1) problems.push('waiting count cut');
        const tags = [...document.querySelectorAll('.office-building-tag')].filter(el => el.offsetWidth);
        if (!tags.length) problems.push('no building names visible');
        for (const tag of tags) {
          const name = tag.querySelector('.office-tag-name');
          if (name.clientWidth < 20 || tag.scrollWidth > tag.clientWidth + 1) problems.push('name or counts cut: ' + tag.title);
        }
        return problems;
      });
      for (const issue of issues) fail('Office phone: ' + issue);
    } finally { await ctx.close(); }
  }, tally);
  // A short stage needs the same space for its tags as a narrow one.
  await net.part('Short Office stage with large text', async () => {
    const ctx = await browser.newContext({ viewport: { width: 960, height: 800 }, locale: 'tr', reducedMotion: 'reduce' });
    try {
      const page = await ctx.newPage();
      await page.goto(`http://127.0.0.1:${port}/?office-fleet=m5#/office`);
      await page.locator('.office-building-tag:visible').first().waitFor();
      await page.evaluate(() => document.documentElement.style.setProperty('--text-scale', '1.5', 'important'));
      const actions = page.locator('.office-actions');
      const toggle = actions.getByRole('button', { name: 'Saat ve etiketler' });
      await toggle.waitFor();
      await page.evaluate(() => document.fonts.ready);
      await page.waitForTimeout(1000);
      const covered = await page.locator('.office-building-tag:visible').evaluateAll(tags => {
        const top = document.querySelector('.office-hud').getBoundingClientRect().top;
        return !tags.length || tags.some(tag => tag.getBoundingClientRect().bottom > top + 1);
      });
      if (covered) fail('Short Office stage: controls cover a building');
      await toggle.click();
      if (await actions.locator('select:visible').count() !== 2) fail('Office time or labels unavailable');
      await toggle.click();
      const labels = await actions.locator('.office-camera-buttons button').allTextContents();
      await actions.getByRole('button', { name: 'Kamera', exact: true }).click();
      for (const label of labels) await page.getByText(label, { exact: true }).filter({ visible: true }).first().waitFor({ timeout: 3000 });
      await page.getByText('Görünümü sıfırla', { exact: true }).filter({ visible: true }).first().click();
      await page.locator('.office-more button').click();
      const machines = page.locator('.office-nav select').first();
      await machines.waitFor();
      if (await machines.locator('option').count() !== 6) fail('Office list must include campus and all five machines');
    } finally { await ctx.close(); }
  }, tally);

  // Just above the compact height the full controls can wrap over the last row of buildings.
  await net.part('Wide Office controls leave the campus labels clear', async () => {
    const ctx = await browser.newContext({ viewport: { width: 960, height: 900 }, locale: 'tr', reducedMotion: 'reduce' });
    try {
      const page = await ctx.newPage();
      await page.goto(`http://127.0.0.1:${port}/?office-fleet=m12#/office`);
      await page.addStyleTag({ content: '.office-stage { max-height: 26rem; }' });
      await page.locator('.office-camera-buttons button:visible').first().waitFor();
      await page.locator('.office-building-tag:visible').first().waitFor();
      await page.evaluate(() => document.fonts.ready);
      await page.waitForTimeout(1000);
      const issues = await page.locator('.office-building-tag:visible, .office-needs-chip:visible').evaluateAll(tags => {
        const top = document.querySelector('.office-hud').getBoundingClientRect().top;
        return tags.filter(tag => tag.getBoundingClientRect().bottom > top + 1).map(tag => tag.title || tag.innerText);
      });
      if (issues.length) fail('Wide Office controls cover ' + issues.join(', '));
    } finally { await ctx.close(); }
  }, tally);

  // t-15922: at 1440 px the two panels leave about 700 px for the scene. In Turkish, with
  // motion reduced, Full screen used to be the only control left on a second row.
  await net.part('Turkish Office controls', async () => {
    const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 }, locale: 'tr', reducedMotion: 'reduce' });
    try {
      const page = await ctx.newPage();
      await page.goto(`http://127.0.0.1:${port}/?office-fleet=m5#/office`);
      await page.locator('.office-machine').first().waitFor();
      await page.locator('.approval-req').first().waitFor();
      await page.locator('.office-building-tag').first().waitFor();
      await page.evaluate(() => document.fonts.ready);
      if (!await page.evaluate(() => document.fullscreenEnabled)) {
        console.log('Turkish Full screen at 1440: skipped (fullscreen unavailable)');
        return;
      }
      const full = page.getByRole('button', { name: 'Tam ekran', exact: true });
      await full.waitFor();
      const bounds = await full.evaluate((button) => {
        const bar = button.closest('.office-actions');
        const rect = button.getBoundingClientRect();
        const stage = bar.closest('.office-stage').getBoundingClientRect();
        const items = [...bar.querySelectorAll('button, label')].filter((el) => el.offsetWidth);
        const row = items.filter((el) => Math.abs(el.getBoundingClientRect().top - rect.top) < 3);
        return { width: stage.width, alone: row.length === 1, outside: rect.left < stage.left || rect.right > stage.right };
      });
      if (bounds.alone || bounds.outside) fail('Turkish Full screen at 1440: ' + JSON.stringify(bounds));
    } finally {
      await ctx.close();
    }
  }, tally);
} finally {
  await browser.close();
  await server.close();
}
if (failures.length) { console.log(`${failures.length} failed`); process.exit(1); }
console.log('office fit: all ok');
