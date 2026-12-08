// Screenshots of Team chat's composer (t-3741, docs/ux/main-window.md) in both themes, from the demo window with `?demo-team-post`: a
// person's post to everyone in a project among the agents' messages, the composer under them, and the composer after a post was sent
// (the demo answers as a hub would; nothing is sent), the recipient's menu open and the right sidebar's Team chat (t-4240), and the
// phone's Team chat screen. Needs the dev server, and playwright-core with a Chromium:
//   cd apps/web && npx vite --port 5199 &
//   PW_DIR=<dir with node_modules/playwright-core> CHROME=<chrome> node scripts/screenshots-team-chat-post.mjs http://localhost:5199/ [outdir]
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { goPlace, shellShown } from './e2e-frame.mjs';
const base = process.argv[2] ?? 'http://localhost:5199/';
const out = process.argv[3] ?? fileURLToPath(new URL('../docs/ux/screens', import.meta.url));
const { chromium } = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
const browser = await chromium.launch({ executablePath: exe, args: ['--no-sandbox'] });
for (const scheme of ['dark', 'light']) {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 860 }, colorScheme: scheme, deviceScaleFactor: 2 });
  const page = await ctx.newPage();
  await page.goto(`${base}?demo-team-post#/demo`);
  await page.locator('.attention-card').waitFor({ timeout: 15000 }).catch(() => {});
  await page.waitForTimeout(900);
  await page.keyboard.press('Escape');
  // The window shell's Team chat place (t-3703); else the rail's Team chat icon.
  if (await shellShown(page)) await goPlace(page, 'Team chat');
  else await page.locator('#rail-messages').click();
  const panel = page.locator('main[data-place="chat"], #inspector-panel').filter({ has: page.locator('.team-composer') }).first();
  await panel.waitFor({ timeout: 15000 });
  await page.mouse.move(0, 0);
  await page.waitForTimeout(400);
  await panel.screenshot({ path: join(out, `team-chat-post-${scheme}.png`) });
  // t-4240: the recipient's menu, open (the window's own menu, each project's name heading its group).
  await panel.getByRole('button', { name: /^To: / }).click();
  await page.getByRole('menu').waitFor({ timeout: 5000 });
  await page.waitForTimeout(200);
  await page.screenshot({ path: join(out, `team-chat-to-menu-${scheme}.png`), clip: await panel.boundingBox() });
  await page.keyboard.press('Escape');
  // Written and sent: the status line says how many agents got it.
  await panel.locator('textarea').fill('Please put your changes in a changelog fragment before five.');
  await panel.locator('button[type="submit"]').click();
  await panel.locator('.team-composer__said', { hasText: /2/ }).waitFor({ timeout: 15000 });
  await page.mouse.move(0, 0);
  await page.waitForTimeout(300);
  await panel.locator('.team-composer').screenshot({ path: join(out, `team-chat-post-sent-${scheme}.png`) });
  // t-4240: the same messages in the right sidebar beside the panes (320 px wide by default): every chip and recipient whole.
  if (await shellShown(page)) {
    await goPlace(page, 'Agents');
    await page.locator('#rail-messages').click();
    const side = page.locator('.shell-end');
    await side.locator('.team-msg').first().waitFor({ timeout: 15000 });
    await page.mouse.move(0, 0);
    await page.waitForTimeout(300);
    await side.screenshot({ path: join(out, `team-chat-sidebar-${scheme}.png`) });
  }
  await ctx.close();
  // The phone's Team chat screen: the same composer under the messages.
  const phone = await browser.newContext({ viewport: { width: 390, height: 844 }, colorScheme: scheme, deviceScaleFactor: 2, isMobile: true, hasTouch: true });
  const p = await phone.newPage();
  await p.goto(`${base}?demo-team-post#/messages`);
  await p.locator('.team-composer').waitFor({ timeout: 15000 });
  await p.locator('.team-composer').scrollIntoViewIfNeeded();
  await p.waitForTimeout(400);
  await p.screenshot({ path: join(out, `team-chat-post-phone-${scheme}.png`) });
  await phone.close();
}
await browser.close();
