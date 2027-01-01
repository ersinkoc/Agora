// Real-browser check for Home without stripes (ADR-0102, redesign PR 2): on the built demo window (#/demo), every agent tile, every request
// card of what needs you and every count, with everything inside them and their ::before and ::after, has no bar on one side: a border is
// the same width on all four sides or absent, and no inset shadow is offset to one side. A tile never glows or pulses (its animation is
// none, with motion allowed) and its shadow is the theme's card shadow or none (ADR-0102's one elevation, Nightfall's neutral
// --card-shadow: never inset, never coloured, never animated); the needs-you pulse is the state mark's only. A diff line's 2 px inset
// gutter in a request card is content, the +/- cue that does not rely on colour, and the only bar allowed. Desktop and phone, dark and
// light. The window's Home opens on the first request when one waits (b2eb572a3, Home is the queue): its card and the Working cards under
// it are checked there, and the Overview (the Home list's last row) is checked for the agents' tiles.
//
//   cd apps/web && npm ci && npm run build
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/e2e-home-no-stripes.mjs
import { createServer } from 'node:http';
import { createRequire } from 'node:module';
import { existsSync, readFileSync } from 'node:fs';
import { extname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { launch } from './e2e-engine.mjs';
import { chooseFrame, goPlace } from './e2e-frame.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
const dist = join(root, 'apps/web/dist');
const pw = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
const types = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.wasm': 'application/wasm' };

const server = createServer((req, res) => {
  const path = join(dist, !req.url || req.url === '/' ? 'index.html' : req.url.split('?')[0]);
  if (!existsSync(path)) { res.writeHead(404).end(); return; }
  res.writeHead(200, { 'content-type': types[extname(path)] ?? 'application/octet-stream' }).end(readFileSync(path));
}).listen(0, '127.0.0.1');
await new Promise((r) => server.once('listening', r));
const base = `http://127.0.0.1:${server.address().port}/#/demo`;

// t-18637: the line of counts above Home's requests is not in their list. When it wraps, every card moves: a press right after answers
// nothing and says so. When its words change and its height does not, the press goes through.
async function place(page) {
  const deny = page.locator('[data-home-ask-cards]').getByRole('button', { name: 'Deny', exact: true }).first();
  // The sample window has no hub, so an answer that is sent fails and says so above the requests: that line is the proof that it was sent.
  const sent = () => page.locator('[data-plugin-notice-needs] [role="alert"]').count();
  const said = () => page.evaluate(() => document.querySelector('[data-answer-moved]')?.textContent ?? '');
  const press = async (words) => {
    await page.mouse.move(1, 1);
    await page.waitForTimeout(800);
    const from = (await deny.boundingBox()).y;
    await page.evaluate((more) => { const line = document.querySelector('.home-asks__facts'); line.append(more); }, words);
    const now = await deny.boundingBox();
    await page.mouse.click(now.x + now.width / 2, now.y + now.height / 2);
    return { by: Math.round(now.y - from), said: await said() };
  };
  const wrong = [];
  const moved = await press(` · ${'and one more agent works '.repeat(12)}`);
  if (moved.by <= 8) wrong.push(`the line of counts did not move the requests (${moved.by} px)`);
  if (!moved.said || await sent()) wrong.push('a press right after the requests moved was taken');
  await page.waitForTimeout(2700);
  const same = await press(' ');
  await page.waitForTimeout(500);
  if (same.by !== 0 || same.said || !await sent()) wrong.push(`a press on requests that did not move was not taken (${JSON.stringify(same)})`);
  return wrong;
}

// What is checked, in the page: each root and every element under it, with its two pseudo-elements.
function inspect() {
  // Only what is laid out counts: a tile with no box shows no stripe, and must not stand in for one that is missing.
  const roots = [...document.querySelectorAll('.fleet-console .tile, .fleet-console .fleet-ask, .fleet-summary .kit-stat, .needs-page__card, .home-asks__cards .approval-req, .home-asks__waiting, .home-working .tile')]
    .filter((el) => el.getClientRects().length > 0);
  const px = (v) => Number.parseFloat(v) || 0;
  // The theme's card shadow, as computed (Nightfall raises cards with a neutral outer shadow, ADR-0024 Amendment D; a flat window has none).
  const probe = document.createElement('div');
  probe.style.boxShadow = 'var(--card-shadow)';
  document.body.append(probe);
  // Read on the page's body: a theme that set --card-shadow on a container instead would make tiles differ from it (a false red, never a
  // false green), so do not loosen the comparison for that; move the probe.
  const cardShadow = getComputedStyle(probe).boxShadow;
  probe.remove();
  const problems = [];
  // The card shadow itself must be an elevation, not a glow: no inset part, and every colour in it neutral (a grey or the ink's own dark,
  // whose channels differ by little; a state's hue differs by far more).
  for (const part of cardShadow === 'none' ? [] : cardShadow.split(/,(?![^(]*\))/)) {
    const [r, g, b] = (part.match(/rgba?\(([^)]*)\)/)?.[1] ?? '').split(/[\s,/]+/).map(Number);
    // A colour that is not read as rgb counts as coloured: the check never passes by not seeing it. A theme writing --shadow with
    // color-mix may be reported as color(srgb …) or oklab(…) and then fails here with that line: read it before loosening the check.
    if (part.includes('inset') || ![r, g, b].every(Number.isFinite) || Math.max(r, g, b) - Math.min(r, g, b) > 32) problems.push(`the theme's card shadow is coloured or inset: ${part.trim()}`);
  }
  const name = (el) => `${el.tagName.toLowerCase()}.${[...el.classList].join('.')}`;
  for (const r of roots) {
    for (const el of [r, ...r.querySelectorAll('*')]) {
      for (const pseudo of [null, '::before', '::after']) {
        const s = getComputedStyle(el, pseudo);
        if (pseudo && (s.content === 'none' || s.content === 'normal')) continue;
        const w = ['Top', 'Right', 'Bottom', 'Left'].map((side) => (s[`border${side}Style`] === 'none' ? 0 : px(s[`border${side}Width`])));
        if (Math.max(...w) > 0 && new Set(w).size > 1) problems.push(`${name(el)}${pseudo ?? ''}: border ${w.join('/')}`);
        // Each inset shadow: "rgb(...) X Y blur spread inset". A ring (0 0 0 n) is fine; any offset is a bar on one side.
        for (const part of s.boxShadow === 'none' ? [] : s.boxShadow.split(/,(?![^(]*\))/)) {
          if (!part.includes('inset')) continue;
          const [x, y] = (part.replace(/rgba?\([^)]*\)|color\([^)]*\)|oklab\([^)]*\)/g, '').match(/-?[\d.]+px/g) ?? []).map(px);
          // A diff's changed line says so by shape as well as colour (app.css `.diff-bar-add/-del`): content, not a state or identity bar; 2 px
          // on either side, should the gutter ever follow a right-to-left line.
          if ((x || y) && !(pseudo === null && el.matches('.approval-diff__line:is(.diff-bar-add, .diff-bar-del)') && Math.abs(x) === 2 && y === 0)) problems.push(`${name(el)}${pseudo ?? ''}: inset shadow ${part.trim()}`);
        }
      }
    }
    if (r.classList.contains('tile')) {
      const s = getComputedStyle(r);
      if (s.animationName !== 'none') problems.push(`${name(r)}: animation ${s.animationName}`);
      // Its shadow is the theme's card shadow or none: never a glow of a state's colour, never one of its own.
      if (s.boxShadow !== 'none' && s.boxShadow !== cardShadow) problems.push(`${name(r)}: shadow ${s.boxShadow}`);
    }
  }
  return { count: { tiles: roots.filter((r) => r.classList.contains('tile')).length, cards: roots.filter((r) => r.classList.contains('fleet-ask') || r.matches('.needs-page__card, .home-asks__cards > *, .home-asks__cards .approval-req')).length, stats: roots.filter((r) => r.classList.contains('kit-stat')).length }, problems };
}

const browser = await launch(pw, { executablePath: exe, args: ['--no-sandbox'] });
let failed = 0;
for (const [vname, viewport, phone] of [['desktop', { width: 1440, height: 900 }, false], ['phone', { width: 390, height: 844 }, true]]) {
  for (const scheme of ['dark', 'light']) {
    const ctx = await browser.newContext({ viewport, colorScheme: scheme, reducedMotion: 'no-preference', ...(phone ? { isMobile: true, hasTouch: true } : {}) });
    await chooseFrame(ctx);
    await ctx.addInitScript(() => { try { localStorage.setItem('agora.attention.mode', 'off'); } catch { /* the check runs without it */ } });
    const page = await ctx.newPage();
    await page.goto(base);
    // Under the window shell Home is a place of its own (the phone draws neither frame's bar, so it stays as it opens).
    if (!phone) await goPlace(page, 'Home');
    // The shell's Home has no stat tiles (t-4241: the status bar and the request card say those counts), nor has the phone's (t-4269:
    // the request first, then the agents); the old frame's has.
    const shell = !phone && (await page.locator('nav.shell-bar').count()) > 0;
    // The window's Home: first as it opens (every request as a card, the Working cards), then one request whole, then its Overview (the agents' tiles). Each view must hold
    // what it is there to show; the old frame's Home holds both at once, as the phone's list does its own.
    const views = shell ? [['requests', '[data-home-ask-cards] .approval-req'], ['request', '.needs-page__card'], ['overview', '.fleet-groups']] : [['home', phone ? '.phone-list' : '.fleet-groups']];
    for (const [view, ready] of views) {
      if (view === 'request') await page.locator('[data-home-queue] .kit-row').first().click();
      if (view === 'overview') await page.locator('.shell-side [data-overview]').click();
      await page.waitForSelector(ready);
      await page.waitForTimeout(800);
      const { count, problems } = await page.evaluate(inspect);
      if (view === 'requests') problems.push(...await place(page));
      // A single unbroken activity line used to widen the entire Working grid behind the inspector.
      if (shell && !await page.locator('[data-working-card] .tile__activity--one').first().evaluate((line) => {
        const grid = line.closest('.fleet-grid--work');
        const text = line.textContent;
        line.textContent = 'x'.repeat(200);
        const fits = grid.clientWidth <= grid.parentElement.clientWidth + 1 && grid.scrollWidth <= grid.clientWidth + 1;
        line.textContent = text;
        return fits;
      })) problems.push('a long activity line pushes Working cards outside Home');
      // The desktop demo has tiles and a request card; the phone draws its own list (redesign PR 13) and no counts.
      const enough = phone ? count.stats === 0
        : view.startsWith('request') ? count.cards >= 1 && count.tiles >= 1 && count.stats === 0
        : view === 'overview' ? count.tiles >= 4 && count.stats === 0
        : count.tiles >= 4 && count.cards >= 1 && count.stats >= 5;
      const label = shell ? `${vname} ${view}` : vname;
      if (!enough || problems.length) { failed++; console.log(`FAIL ${label} ${scheme} ${JSON.stringify(count)}`); for (const p of problems) console.log(`  ${p}`); }
      else console.log(`ok   ${label} ${scheme}: ${count.tiles} tiles, ${count.cards} request cards, ${count.stats} counts, no bar on one side`);
    }
    await ctx.close();
  }
}
await browser.close();
server.close();
process.exit(failed ? 1 : 0);
