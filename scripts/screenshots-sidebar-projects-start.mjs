// Start an agent in a project from the left list (docs/ux/sidebar-projects.md, t-2307): the development page's demo fleet through the web
// app's own Vite (no hub), with a project list and each project's usual agent kept in the browser. website's usual agent is on Laptop;
// login-fix's is on Windows PC, which is offline, so its + uses Laptop and the project says so. Opens website's ⋯ (its start entries),
// starts its usual agent with +, and login-fix's with `a` on its focused row; the demo page's start never brings an agent, so both stay
// "Starting…". Checks the menu, the cards, the offline note, UI words only and that nothing spills sideways (with reduced motion, so a pulsing mark is not caught mid-pulse); writes
// docs/ux/screens/sidebar-projects-start-{menu,starting}-{dark,light}.png. Exit 1 on a failed check.
//   cd apps/web && npm ci
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/screenshots-sidebar-projects-start.mjs [outdir]
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const web = fileURLToPath(new URL('../apps/web', import.meta.url));
const out = process.argv[2] ?? fileURLToPath(new URL('../docs/ux/screens', import.meta.url));
const requireWeb = createRequire(join(web, 'package.json'));
const { createServer } = await import(pathToFileURL(requireWeb.resolve('vite')).href);
const { chromium } = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;

const now = Date.now();
const list = { 'agora-projects': 1, projects: {
  'demo-login': { name: 'login-fix', folders: [{ node: 'laptop', path: '/home/dev/login' }], pinned: true, at: now - 86_400_000 },
  'demo-website': { name: 'website', folders: [{ node: 'laptop', path: '/home/dev/website' }, { node: 'winpc', path: 'C:\\dev\\website' }], pinned: true, at: now - 3_600_000 },
} };
const starts = {
  'demo-website': { node: 'laptop', kind: 'claude-code', path: '/home/dev/website', at: now - 600_000 },
  'demo-login': { node: 'winpc', kind: 'codex', path: 'C:\\dev\\login-fix', at: now - 900_000 },
};
const internal = /\b(grant|binding|mesh|node|hub|run id|checkout|workspace)\b/i;

const server = await createServer({ root: web, configFile: join(web, 'vite.config.ts'), server: { host: '127.0.0.1', port: 0, strictPort: false, hmr: false, watch: null }, logLevel: 'error' });
await server.listen();
const url = server.resolvedUrls.local[0];
const browser = await chromium.launch({ executablePath: exe, args: ['--no-sandbox', '--font-render-hinting=none'] });
let failed = 0;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed++; };
const shot = async (el, name) => { const path = join(out, name); await el.screenshot({ path }); console.log(path); };
const spills = (el) => el.evaluate((e) => [e, ...e.querySelectorAll('*')].filter((x) => x.scrollWidth > x.clientWidth + 1 && getComputedStyle(x).overflowX === 'visible'
  && x.tagName !== 'INPUT' && !x.classList.contains('kit-avatar')).map((x) => `${x.tagName.toLowerCase()}.${[...x.classList].join('.')}`));
const fits = async (el, what) => { const s = await spills(el); check(s.length === 0, `${what}: nothing spills sideways${s.length ? ` (${s.slice(0, 4).join(', ')})` : ''}`); };
try {
  for (const theme of ['dark', 'light']) {
    const ctx = await browser.newContext({ viewport: { width: 1280, height: 1100 }, locale: 'en-US', colorScheme: theme, reducedMotion: 'reduce' });
    await ctx.addInitScript(([projects, usual]) => {
      try {
        if (sessionStorage.getItem('seeded')) return;
        sessionStorage.setItem('seeded', '1');
        localStorage.setItem('agora.attention.mode', 'off');
        // The window opens on Home since the shell frame (t-3703); the list is on the Agents place.
        localStorage.setItem('agora.shell.place', 'agents');
        localStorage.setItem('agora.projects.v1', projects);
        localStorage.setItem('agora.project-starts.v1', usual);
      } catch { /* the defaults then */ }
    }, [JSON.stringify(list), JSON.stringify(starts)]);
    const page = await ctx.newPage();
    await page.goto(url);
    const side = page.locator('[data-region="sidebar"]');
    await side.waitFor({ timeout: 30000 });
    const website = side.locator('[data-group="demo-website"]');
    const login = side.locator('[data-group="demo-login"]');
    await website.waitFor({ timeout: 15000 });

    // + names what it does.
    // The kind's name once the machine listed its kinds, its id before (as the design's example).
    check(/^Start (Claude Code|claude-code) in website on Laptop$/.test(await website.locator('[data-project-plus="start"]').getAttribute('aria-label') ?? ''), `${theme}: website's + starts its usual agent on Laptop`);
    check((await login.locator('[data-project-plus="start"]').getAttribute('aria-label') ?? '').includes('(Windows PC is offline)'), `${theme}: login-fix's + uses another machine and says why`);
    check(((await login.locator('[data-project-offline]').textContent()) ?? '').includes('Windows PC is offline'), `${theme}: login-fix says its usual machine is offline`);
    check(await login.locator('[data-project-offline] button', { hasText: 'Use Laptop' }).count() === 1, `${theme}: with Use Laptop`);

    // The menu: the start entries before the project's own.
    await website.locator('button[aria-label="Actions for website"]').click();
    const menu = page.locator('[role=menu]');
    await menu.waitFor({ timeout: 5000 });
    await menu.locator('[role=menuitemradio]', { hasText: 'Claude Code' }).first().waitFor({ timeout: 5000 });
    const entries = await menu.locator('[role=menuitem], [role=menuitemradio]').evaluateAll((xs) => xs.map((x) => ({ text: x.textContent?.trim(), checked: x.getAttribute('aria-checked'), disabled: x.hasAttribute('disabled') || x.getAttribute('aria-disabled') === 'true' })));
    const entry = (start) => entries.find((e) => e.text?.startsWith(start));
    check(entry('Start an agent in website')?.disabled === true, `${theme}: the menu opens with "Start an agent in website"`);
    check(entry('Claude Code')?.checked === 'true', `${theme}: the usual kind is ticked`);
    check(entry('Gemini CLI')?.disabled === true && (entry('Gemini CLI')?.text ?? '').includes('not on Laptop'), `${theme}: a kind Laptop lacks is dimmed, "not on Laptop"`);
    check(entry('Laptop')?.checked === 'true' && entry('Windows PC')?.disabled === true, `${theme}: On lists the project's machines, the offline one dimmed`);
    check(!!entry('More options') && !!entry('Unpin') && !!entry('Remove from list'), `${theme}: More options…, then the project's own entries`);
    check(!internal.test((await menu.textContent()) ?? ''), `${theme}: the menu uses UI words only`);
    await shot(menu, `sidebar-projects-start-menu-${theme}.png`);
    await page.keyboard.press('Escape');

    // + on website, `a` on login-fix's focused row: both show a start on its way.
    await website.locator('[data-project-row]').hover();
    await website.locator('[data-project-plus]').click();
    await website.locator('[data-project-starting="starting"]').waitFor({ timeout: 5000 });
    check(((await website.locator('[data-project-starting]').textContent()) ?? '').includes('Starting… · Laptop'), `${theme}: website says "Starting… · Laptop"`);
    await login.locator('[data-project-row]').focus();
    await page.keyboard.press('a');
    await login.locator('[data-project-starting="starting"]').waitFor({ timeout: 5000 });
    check(((await login.locator('[data-project-starting]').textContent()) ?? '').includes('Starting… · Laptop'), `${theme}: a on login-fix starts it on Laptop`);
    check(!internal.test((await side.textContent()) ?? ''), `${theme}: the list uses UI words only`);
    await fits(side, theme);
    await page.mouse.move(0, 0);
    await shot(side, `sidebar-projects-start-starting-${theme}.png`);
    await ctx.close();
  }
} finally {
  await browser.close();
  await server.close();
}
if (failed) process.exit(1);
