// The left list grouped by project (docs/ux/sidebar-projects.md, t-2306): the development page's demo fleet through the web app's own
// Vite (no hub), with a project list kept in the browser (ADR-0157's fallback): one pinned project, one with no agents, and one removed,
// whose agent shows under Other agents. Then Add a project with a folder the demo machine answers for, and Remove from list on a project
// agents run in. Checks the order of the rows, UI words only and that nothing scrolls sideways; writes
// docs/ux/screens/sidebar-{list,add,remove}-{dark,light}.png and sidebar-list-{dark,light}-narrow.png (900 px, the list above the panes).
// Exit 1 on a failed check.
//   cd apps/web && npm ci
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/screenshots-sidebar-projects.mjs [outdir]
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { createServer } from './vite-server.mjs';

const web = fileURLToPath(new URL('../apps/web', import.meta.url));
const out = process.argv[2] ?? fileURLToPath(new URL('../docs/ux/screens', import.meta.url));
const { chromium } = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;

const now = Date.now();
const list = { 'agora-projects': 1, projects: {
  'demo-login': { name: 'login-fix', folders: [{ node: 'laptop', path: '/home/dev/login-fix' }], pinned: true, at: now - 86_400_000 },
  'demo-website': { name: 'website', folders: [{ node: 'laptop', path: '/home/dev/website' }], pinned: false, at: now - 3_600_000 },
  'demo-ui': { removed: true, at: now - 60_000 },
} };
const internal = /\b(grant|binding|mesh|node|hub|run id|checkout|workspace)\b/i;

const server = await createServer({ root: web, configFile: join(web, 'vite.config.ts'), server: { host: '127.0.0.1', port: 0, strictPort: false, hmr: false }, logLevel: 'error' });
await server.listen();
const url = server.resolvedUrls.local[0];
const browser = await chromium.launch({ executablePath: exe, args: ['--no-sandbox', '--font-render-hinting=none'] });
let failed = 0;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed++; };
const shot = async (el, name) => { const path = join(out, name); await el.screenshot({ path }); console.log(path); };
// The elements that spill sideways (an avatar's needs-you dot and an agent's state ring sit on its edge by design), named for the log.
const spills = (el) => el.evaluate((e) => [e, ...e.querySelectorAll('*')].filter((x) => x.scrollWidth > x.clientWidth + 1 && getComputedStyle(x).overflowX === 'visible'
  && x.tagName !== 'INPUT' && !x.matches('.kit-avatar, .state-ring, :has(> .kit-avatar:only-child), :has(> .state-ring:only-child)')).map((x) => `${x.tagName.toLowerCase()}.${[...x.classList].join('.')}`));
const fits = async (el, what) => { const s = await spills(el); check(s.length === 0, `${what}: nothing spills sideways${s.length ? ` (${s.slice(0, 4).join(', ')})` : ''}`); };
try {
  for (const [width, suffix] of [[1280, ''], [900, '-narrow']]) {
    for (const theme of ['dark', 'light']) {
      const ctx = await browser.newContext({ viewport: { width, height: suffix ? 820 : 1300 }, locale: 'en-US', colorScheme: theme, reducedMotion: 'reduce' });
      await ctx.addInitScript((value) => {
        try {
          if (sessionStorage.getItem('seeded')) return;
          sessionStorage.setItem('seeded', '1');
          localStorage.setItem('agora.attention.mode', 'off');
          // The window opens on Home; the list is on the Agents place.
          localStorage.setItem('agora.shell.place', 'agents');
          localStorage.setItem('agora.projects.v1', value);
        } catch { /* the defaults then */ }
      }, JSON.stringify(list));
      const page = await ctx.newPage();
      await page.goto(url);
      const side = page.locator('[data-region="sidebar"]');
      if (suffix) {
        // Under 1024 px the list starts hidden; a press on Agents in the icon bar, where the window is already, shows it above the panes.
        await page.locator('nav.shell-bar').waitFor({ timeout: 30000 });
        if (!(await side.count())) await page.locator('nav.shell-bar button[aria-label^="Agents"]').click();
      }
      await side.waitFor({ timeout: 30000 });
      await side.locator('[data-group]').first().waitFor({ timeout: 15000 });
      const groups = await side.locator('[data-group]').evaluateAll((g) => g.map((x) => x.getAttribute('data-group')));
      // The demo fleet also has agents whose machine gave no project id (`local:` rows); the kept ones fall in among them by time.
      const kept = groups.filter((g) => !g.startsWith('local:'));
      check(JSON.stringify(kept) === JSON.stringify(['demo-login', 'demo-api-tests', 'demo-docs', 'demo-website']) && groups[0] === 'demo-login', `${theme}${suffix}: pinned first, then by the newest start (${groups})`);
      check(await side.locator('[data-group="demo-website"] [data-project-empty]').count() === 1, `${theme}${suffix}: the kept project with no agents says so`);
      check(((await side.locator('[data-sidebar-other]').textContent()) ?? '').includes('wrongstack · rose'), `${theme}${suffix}: the removed project's agent is under Other agents`);
      check(!internal.test((await side.textContent()) ?? ''), `${theme}${suffix}: UI words only`);
      await fits(side, `${theme}${suffix}`);
      // On a narrow window the list keeps about a third of the height: show its projects rather than its tools.
      if (suffix) await side.locator('nav').evaluate((nav) => { const h = nav.querySelector('[data-sidebar-heading]'); if (h) nav.scrollTop = h.offsetTop - nav.offsetTop; });
      await shot(side, `sidebar-list-${theme}${suffix}.png`);
      if (!suffix) {
        await side.locator('[data-project-add-open="foot"]').click();
        const add = page.locator('[data-project-add]');
        await add.waitFor({ timeout: 5000 });
        await add.locator('button', { hasText: 'docs' }).first().click();
        await add.locator('[data-project-add-chosen]').waitFor({ timeout: 5000 });
        await add.locator('input[type=checkbox]').check();
        check(!internal.test((await add.textContent()) ?? ''), `${theme}: Add uses UI words only`);
        await fits(add, `${theme}: Add`);
        await shot(add, `sidebar-add-${theme}.png`);
        await add.locator('[data-project-add-confirm]').click();
        await add.waitFor({ state: 'detached', timeout: 5000 });
        const after = await side.locator('[data-group]').evaluateAll((g) => g.map((x) => x.getAttribute('data-group')));
        check(after[0] === 'demo-docs' || after[1] === 'demo-docs', `${theme}: the added, pinned project is with the pinned ones (${after})`);

        await side.locator('[data-group="demo-api-tests"] button[aria-label="Actions for api-tests"]').click();
        await page.locator('[role=menu] [role=menuitem]', { hasText: 'Remove from list' }).click();
        const remove = page.locator('[data-project-remove]');
        await remove.waitFor({ timeout: 5000 });
        check(await remove.evaluate((d) => d.contains(document.activeElement) && document.activeElement?.textContent === 'Keep it'), `${theme}: Keep it is the answer in focus`);
        check(!internal.test((await remove.textContent()) ?? ''), `${theme}: Remove uses UI words only`);
        await shot(remove, `sidebar-remove-${theme}.png`);
      }
      await ctx.close();
    }
  }
} finally {
  await browser.close();
  await server.close();
}
if (failed) process.exit(1);
