// A project's Team tab (ADR-0155 slice 1) as its owner sees it, in both themes of the gallery (`#/gallery`), at a desktop and a phone
// width: the leader on top, every role with its machine and whether its run is live, the owner's buttons, and the five roles'
// descriptions; then Change leader with an agent chosen, before anything is sent; then the project's Board with each card's role and
// the filter by role. It also checks that nothing scrolls sideways on the phone and that the text uses no internal words.
// Screenshots: docs/ux/screens/team-{dark,light}{,-narrow}.png, team-leader-{dark,light}{,-narrow}.png,
// team-board-{dark,light}{,-narrow}.png, team-board-filter-{dark,light}.png, and (t-2126) team-start-{dark,light}{,-narrow}.png and
// team-start-dialog-{dark,light}{,-narrow}.png: Start an agent with a role, and the agents started for a role waiting to be given it;
// (t-2128) team-permission-{dark,light}{,-narrow}.png: Renew what the leader may do, over the Team box that shows it in force, with
// (t-2156) the row for moving a task when an agent's plan runs out, offered unticked where the board's writer acts on it.
//   cd apps/web && npm run build
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/screenshots-team.mjs [dist] [outdir]
import { createServer } from 'node:http';
import { existsSync, readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { extname, join } from 'node:path';
import { hubHeaders } from './hub-headers.mjs';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('..', import.meta.url));
const dist = process.argv[2] ?? join(root, 'apps/web/dist');
const out = process.argv[3] ?? join(root, 'docs/ux/screens');
const { chromium } = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
const types = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.wasm': 'application/wasm', '.svg': 'image/svg+xml' };
const server = createServer((req, res) => {
  const url = (req.url ?? '/').split('?')[0];
  const path = join(dist, url === '/' ? 'index.html' : url);
  if (!existsSync(path)) { res.writeHead(404, hubHeaders(url, false)).end(); return; }
  res.writeHead(200, { ...hubHeaders(url, true, req.headers.host), 'content-type': types[extname(path)] ?? 'application/octet-stream' }).end(readFileSync(path));
}).listen(0, '127.0.0.1');
await new Promise((r) => server.once('listening', r));
const browser = await chromium.launch({ executablePath: exe, args: ['--no-sandbox'] });
let failed = 0;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed++; };
try {
  for (const [width, suffix] of [[1280, ''], [390, '-narrow']]) {
    // The phone's Team box is taller than 900 px: a shot of an element taller than the viewport comes out shifted, so the phone's is taller.
    const ctx = await browser.newContext({ viewport: { width, height: width < 600 ? 1600 : 900 }, locale: 'en-US', hasTouch: width < 600 });
    await ctx.addInitScript(() => { try { localStorage.setItem('agora.attention.mode', 'off'); } catch { /* the default then */ } });
    const page = await ctx.newPage();
    await page.goto(`http://127.0.0.1:${server.address().port}/#/gallery`);
    // The gallery's sticky bars would cover the top of a panel scrolled under them.
    await page.addStyleTag({ content: '.sticky { position: static !important; }' });
    for (const theme of ['dark', 'light']) {
      const box = page.locator(`.theme-panel[data-theme="${theme}"] [data-polish-team]`);
      await box.waitFor({ timeout: 15000 });
      await box.scrollIntoViewIfNeeded();
      const states = await box.locator('[data-team-state]').evaluateAll((rows) => rows.map((r) => r.getAttribute('data-team-state')));
      check(JSON.stringify(states) === JSON.stringify(['live', 'offline', 'not-running', 'offline']), `${theme}${suffix}: leader first and each row's state (${states})`);
      const text = (await box.textContent()) ?? '';
      check(!/\b(grant|binding|mesh|node|hub|run id)\b/i.test(text), `${theme}${suffix}: no internal words`);
      const sideways = await box.evaluate((el) => el.scrollWidth > el.clientWidth + 1);
      check(!sideways, `${theme}${suffix}: nothing scrolls sideways`);
      const shot = join(out, `team-${theme}${suffix}.png`);
      await box.screenshot({ path: shot });
      console.log(shot);

      // The dialog opens over the whole page, in the page's own theme: the page follows the system's.
      await page.emulateMedia({ colorScheme: theme });
      await box.locator('button', { hasText: 'Change leader' }).click();
      const dialog = page.locator('[data-team-dialog="leader"]');
      await dialog.waitFor({ timeout: 5000 });
      check(await dialog.locator('[data-team-candidate="laptop/a1"]').count() === 0, `${theme}${suffix}: the current leader is not offered`);
      await dialog.locator('[data-team-candidate="laptop/a4"]').click();
      const confirm = (await dialog.locator('[data-team-confirm]').textContent()) ?? '';
      check(confirm.includes('keeps no role'), `${theme}${suffix}: the confirmation says the old leader keeps no role`);
      check(!/\b(grant|binding|mesh|node|hub|run id)\b/i.test((await dialog.textContent()) ?? ''), `${theme}${suffix}: no internal words in the dialog`);
      check(await dialog.evaluate((el) => el.scrollWidth <= el.clientWidth + 1), `${theme}${suffix}: the dialog does not scroll sideways`);
      const dialogShot = join(out, `team-leader-${theme}${suffix}.png`);
      await dialog.screenshot({ path: dialogShot });
      console.log(dialogShot);
      await page.keyboard.press('Escape');
      await dialog.waitFor({ state: 'detached', timeout: 5000 });

      // t-2128: what the leader may do, in force with its end, and Renew's dialog with it ticked.
      const permission = box.locator('[data-team-permission]');
      check(await permission.getAttribute('data-team-permission') === 'in-force', `${theme}${suffix}: the leader's permission is in force`);
      check(/^Until /.test((await permission.locator('[data-team-permission-until]').textContent()) ?? ''), `${theme}${suffix}: the permission says until when`);
      await box.locator('[data-team-permission-open]').click();
      const renew = page.locator('[data-team-dialog="permission"]');
      await renew.waitFor({ timeout: 5000 });
      const ticked = await renew.locator('[data-team-permission-action]').evaluateAll((b) => b.filter((x) => x.checked).map((x) => x.getAttribute('data-team-permission-action')));
      check(JSON.stringify(ticked) === JSON.stringify(['create', 'give']), `${theme}${suffix}: Renew starts from what the leader may do (${ticked})`);
      check(await renew.locator('[data-team-permission-action="move_on_quota"]').count() === 1, `${theme}${suffix}: moving a task when a plan runs out is offered`);
      check(!/\b(grant|binding|mesh|node|hub|run id)\b/i.test((await renew.textContent()) ?? ''), `${theme}${suffix}: no internal words in the permission dialog`);
      check(await renew.evaluate((el) => el.scrollWidth <= el.clientWidth + 1), `${theme}${suffix}: the permission dialog does not scroll sideways`);
      const renewShot = join(out, `team-permission-${theme}${suffix}.png`);
      await renew.screenshot({ path: renewShot });
      console.log(renewShot);
      await page.keyboard.press('Escape');
      await renew.waitFor({ state: 'detached', timeout: 5000 });

      // t-2126: Start an agent with a role, and agents started from a role preset waiting for their role (starting, waiting to connect,
      // there to be given it).
      await page.emulateMedia({ colorScheme: null });
      const start = page.locator(`.theme-panel[data-theme="${theme}"] [data-polish-team-start]`);
      await start.scrollIntoViewIfNeeded();
      const waits = await start.locator('[data-team-start]').evaluateAll((rows) => rows.map((r) => r.getAttribute('data-team-start-state')));
      check(JSON.stringify(waits) === JSON.stringify(['ready', 'waiting', 'starting']), `${theme}${suffix}: each started agent's state (${waits})`);
      check(await start.locator('[data-team-action="give-started"]').count() === 1, `${theme}${suffix}: only the agent that is there can be given its role`);
      check(!/\b(grant|binding|mesh|node|hub|run id|preset)\b/i.test((await start.textContent()) ?? ''), `${theme}${suffix}: no internal words in the started rows`);
      check(await start.evaluate((el) => el.scrollWidth <= el.clientWidth + 1), `${theme}${suffix}: the started rows do not scroll sideways`);
      const startShot = join(out, `team-start-${theme}${suffix}.png`);
      await start.screenshot({ path: startShot });
      console.log(startShot);
      await page.emulateMedia({ colorScheme: theme });
      await start.locator('[data-team-start-open]').click();
      const chooser = page.locator('[data-team-dialog="start"]');
      await chooser.waitFor({ timeout: 5000 });
      const roles = await chooser.locator('[data-team-role]').evaluateAll((r) => r.map((x) => x.getAttribute('data-team-role')));
      check(JSON.stringify(roles) === JSON.stringify(['leader', 'developer', 'reviewer', 'communications', 'board_keeper']), `${theme}${suffix}: the five roles to start for`);
      check(await chooser.evaluate((el) => el.scrollWidth <= el.clientWidth + 1), `${theme}${suffix}: the role chooser does not scroll sideways`);
      const chooserShot = join(out, `team-start-dialog-${theme}${suffix}.png`);
      await chooser.screenshot({ path: chooserShot });
      console.log(chooserShot);
      await page.keyboard.press('Escape');
      await chooser.waitFor({ state: 'detached', timeout: 5000 });

      // The project's Board: each card with its holder's role, then filtered to one role.
      const tasks = page.locator(`.theme-panel[data-theme="${theme}"] [data-polish-team-board]`);
      await tasks.scrollIntoViewIfNeeded();
      const badges = await tasks.locator('[data-task-id]').evaluateAll((cards) => cards.map((c) => c.querySelector('[data-team-role-badge]')?.textContent ?? '-'));
      check(JSON.stringify(badges) === JSON.stringify(['-', 'Leader', 'Developer', '-', 'Reviewer']), `${theme}${suffix}: each card's role (${badges})`);
      check(await tasks.evaluate((el) => el.scrollWidth <= el.clientWidth + 1), `${theme}${suffix}: the Board does not scroll sideways`);
      // On a phone the Board's tools scroll in their own strip: show its Roles row, as a person scrolling to it would see it.
      const roleRow = tasks.locator('[data-board-role]').first();
      await roleRow.scrollIntoViewIfNeeded();
      check(await roleRow.isVisible(), `${theme}${suffix}: the Roles filter can be reached`);
      const boardShot = join(out, `team-board-${theme}${suffix}.png`);
      await tasks.screenshot({ path: boardShot });
      console.log(boardShot);
      await tasks.locator('[data-board-role="developer"]').click();
      const kept = await tasks.locator('[data-task-id]').evaluateAll((cards) => cards.map((c) => c.getAttribute('data-task-id')));
      check(JSON.stringify(kept) === JSON.stringify(['auth/t3']), `${theme}${suffix}: the role filter keeps the developer's card (${kept})`);
      if (!suffix) {
        const filterShot = join(out, `team-board-filter-${theme}.png`);
        await tasks.screenshot({ path: filterShot });
        console.log(filterShot);
      }
      await tasks.locator('[data-board-role="developer"]').click();
    }
    await ctx.close();
  }
} finally {
  await browser.close();
  server.close();
}
if (failed) process.exit(1);
