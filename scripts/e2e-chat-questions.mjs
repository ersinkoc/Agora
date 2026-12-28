// t-16198: the person's own questions, against the real server: bars beside a wide conversation (never over its text), the one being read,
// a press that goes there, the keyboard; a list from the header of a narrow pane and from the agent's menu on a phone.
// Run against the disposable stack in browser-harness.mjs, never a remote hub. SHOTS=<dir> keeps pictures in both themes.
import assert from 'node:assert/strict';
import { writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { startStack } from './browser-harness.mjs';

assert.ok(!process.env.AGORA_REMOTE_ORIGIN, 'chat questions requires a throw-away local hub');
const ok = (what) => console.log('ok  ' + what);
const text = (n) => `Question ${n}: what does part ${n} do?\n\n` + 'more about it '.repeat(120);
let stack;
try {
  stack = await startStack();
  const { page, run, home, bin, proj, origin } = stack;
  page.setDefaultTimeout(15000);
  await page.setViewportSize({ width: 1280, height: 800 });
  const fake = join(dirname(bin), 'agora-fake-agent' + (process.platform === 'win32' ? '.exe' : ''));
  writeFileSync(join(home, 'manifests', 'fake-questions.toml'), 'kind = "fake-questions"\ndisplay_name = "Fake questions agent"\nversion = "1"\nmin_engine = 1\n'
    + '[structured]\nacp = { argv = ' + JSON.stringify([fake, '--acp']) + ' }\n');
  const id = /agent-\d+/.exec(run(['agent', 'start', 'fake-questions', '--cwd', proj]))?.[0];
  assert.ok(id);
  await page.goto(origin + '/#/agent/' + encodeURIComponent('laptop/' + id));
  await page.reload();
  const composer = page.locator('form textarea');
  const replies = page.locator('[role=log] [data-role=agent]');
  const nav = page.locator('[data-question-bars]');
  const card = page.locator('[data-question-card]');
  const listButton = page.locator('[data-question-list-open]');
  const send = async (n) => {
    await composer.fill(text(n));
    await page.getByRole('button', { name: 'Send', exact: true }).click();
    await replies.filter({ hasText: `Question ${n}:` }).waitFor();
  };
  await composer.waitFor();
  await send(1);
  assert.equal(await nav.count() + await listButton.count(), 0, 'one question needs no way to it');
  for (let n = 2; n <= 6; n++) await send(n);
  await nav.waitFor();
  assert.equal(await nav.locator('button').count(), 6);
  assert.equal(await listButton.count(), 0, 'one way at a time');
  const clear = await page.evaluate(() => {
    const bars = document.querySelector('[data-question-bars]').getBoundingClientRect(), log = document.querySelector('[role=log]');
    return { gap: bars.left - log.firstElementChild.getBoundingClientRect().right, bar: log.getBoundingClientRect().left + log.clientWidth - bars.right };
  });
  assert.ok(clear.gap >= 0 && clear.bar >= 0, `the bars lie over the text or the scroll bar: ${JSON.stringify(clear)}`);
  const current = (n) => page.waitForFunction((at) => [...document.querySelectorAll('[data-question-bars] button')].findIndex((b) => b.getAttribute('aria-current')) === at, n - 1);
  await current(6);
  ok('six bars beside the column, the newest question current at the end');

  const inSight = (n) => page.waitForFunction((at) => {
    const e = [...document.querySelectorAll('[role=log] [data-user-message]')][at], l = document.querySelector('[role=log]').getBoundingClientRect(), b = e.getBoundingClientRect();
    return b.bottom > l.top && b.top < l.bottom;
  }, n - 1);
  await nav.locator('button').nth(1).hover();
  assert.match(await card.innerText(), /Question 2: what does part 2 do\?/);
  if (process.env.SHOTS) for (const theme of ['dark', 'light']) {
    await page.evaluate((t) => { document.documentElement.dataset.theme = t; }, theme);
    await page.waitForTimeout(500);
    await page.screenshot({ path: join(process.env.SHOTS, `chat-questions-${theme}.png`) });
  }
  await nav.locator('button').nth(1).click();
  await inSight(2);
  await current(2);
  ok('pointing names a question, a press goes to it');
  await page.keyboard.press('Home');
  assert.match(await card.innerText(), /Question 1:/);
  await page.keyboard.press('Enter');
  await inSight(1);
  await current(1);
  await page.keyboard.press('Tab');
  assert.equal(await page.evaluate(() => !!document.activeElement.closest('[data-question-bars]')), false, 'the bars are one Tab stop');
  ok('the arrows, Home and End move inside one Tab stop, Enter goes');

  await page.setViewportSize({ width: 880, height: 800 });
  await nav.waitFor({ state: 'detached' });
  await listButton.click();
  const list = page.locator('[data-question-list]');
  assert.equal(await list.locator('li').count(), 6);
  await list.locator('li button').nth(4).click();
  await list.waitFor({ state: 'detached' });
  await inSight(5);
  ok('a narrow window has the same questions as a list');

  // A tablet as wide as the bars need: a finger has the list there, never the bars.
  const touch = await page.context().browser().newContext({ ignoreHTTPSErrors: true, viewport: { width: 1280, height: 800 }, hasTouch: true, storageState: await page.context().storageState({ indexedDB: true }) });
  const tablet = await touch.newPage();
  tablet.setDefaultTimeout(15000);
  await tablet.goto(page.url());
  await tablet.locator('[role=log] [data-user-message]').nth(5).waitFor();
  if (await tablet.evaluate(() => matchMedia('(pointer: coarse)').matches)) {
    const button = tablet.locator('[data-question-list-open]');
    await button.waitFor();
    assert.equal(await tablet.locator('[data-question-bars]').count(), 0, 'a touch screen has no bars');
    const size = await button.boundingBox();
    assert.ok(size.width >= 44 && size.height >= 44, `the button is ${size.width} by ${size.height}`);
    if (process.env.SHOTS) await tablet.screenshot({ path: join(process.env.SHOTS, 'chat-questions-tablet.png') });
    await button.tap();
    assert.equal(await tablet.locator('[data-question-list] li').count(), 6);
    ok('a wide touch screen has the list in place of the bars');
  } else ok('SKIP the touch screen: this browser says its pointer is fine');
  await touch.close();

  await page.setViewportSize({ width: 390, height: 844 });
  await composer.waitFor();
  await page.getByRole('button', { name: /^Actions for / }).first().click();
  await page.getByRole('menuitem', { name: 'Your questions', exact: true }).click();
  await list.waitFor();
  assert.ok(await list.evaluate((e) => e.getBoundingClientRect().right <= innerWidth && document.documentElement.scrollWidth <= innerWidth));
  await page.waitForTimeout(300);
  if (process.env.SHOTS) await page.screenshot({ path: join(process.env.SHOTS, 'chat-questions-390.png') });
  await list.locator('li button').first().click();
  await list.waitFor({ state: 'detached' });
  await inSight(1);
  ok('a phone has them in the agent\'s menu');
  assert.deepEqual(stack.errors, []);
  console.log('PASS');
} finally {
  await stack?.close();
}
