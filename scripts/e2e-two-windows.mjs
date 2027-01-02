// t-13484: a computer and a phone open on one hub never tell different stories about a request.
//   F518660: both answer the same request at once. Whoever came second is told what it became, not "The request was not valid
//   (field: approval_id)", and the words stay behind when they go to another place.
//   What was looked at on the phone is not new on the computer.
//   ADR-0203: removing the phone ends its sign-in. The computer stays signed in.
//   t-19125: signed in again, the removed phone offers no answer and says why, for as long as the request waits.
// Only agora-fake-agent. See browser-harness.mjs for prerequisites; E2E_ENGINE=webkit runs it as an iPhone's engine.
import { mkdirSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { checkA11y, collectPageErrors, root, startStack } from './browser-harness.mjs';
import { goPlace, pressAnswer } from './e2e-frame.mjs';

const webkit = process.env.E2E_ENGINE === 'webkit';
const shots = process.env.AGORA_SCREENSHOTS;
let failed = 0;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed++; };
const wait = (ms) => new Promise((r) => { setTimeout(r, ms); });
/** A card takes no answer in its first second (it may have come up under a finger). */
const SETTLED_MS = 1500;

let stack;
try {
  const fake = join(dirname(process.env.AGORA_TEST_BINARY ?? process.env.AGORA_PERF_BIN ?? join(root, 'target/debug/agora')), `agora-fake-agent${process.platform === 'win32' ? '.exe' : ''}`);
  stack = await startStack({ viewport: { width: 1280, height: 860 }, manifests: {
    'holds.toml': `kind = "holds"\ndisplay_name = "Holds"\nversion = "1"\nmin_engine = 1\n[structured]\nacp = { argv = ${JSON.stringify([fake, '--acp'])} }\n`,
  } });
  const { page: desk, start, origin, run, work, proj, errors } = stack;
  await start('Fake chat agent');
  const chat = new URL(desk.url()).hash;
  await desk.waitForSelector('form textarea');
  const context = await desk.context().browser().newContext({ ignoreHTTPSErrors: true, viewport: { width: 390, height: 844 }, hasTouch: true, ...(webkit ? {} : { isMobile: true }) });
  const phone = await context.newPage();
  phone.setDefaultTimeout(20000);
  collectPageErrors(phone, errors, webkit);
  const signInPhone = async () => {
    await phone.goto(`${origin}/`);
    await phone.waitForSelector('button[type=submit]');
    const code = run(['hub', 'login', '--hub-dir', join(work, 'hub')]).match(/app: (\S+) \(/)[1];
    for (let i = 0; i < 20 && (await phone.inputValue('input')) !== code; i++) { await phone.fill('input', code); await wait(150); }
    await phone.tap('button[type=submit]');
    await phone.waitForSelector('.phone__bottom');
  };
  await signInPhone();
  const go = (page, hash) => page.evaluate((h) => { window.location.hash = h; }, hash);
  await go(phone, '#/device/devices');
  const trust = (await phone.locator('.codebox').first().innerText()).trim().split(/\s+/);
  run(['node', 'trust', trust[3], trust[4]]);
  await go(phone, chat);
  await phone.waitForSelector('form textarea');

  const says = (page) => page.evaluate(() => document.body.innerText.replace(/\s+/g, ' '));
  const allow = (page) => page.getByRole('button', { name: 'Allow', exact: true }).last();
  const deny = (page) => page.getByRole('button', { name: 'Deny', exact: true }).last();
  const tell = async (words) => { await desk.fill('form textarea', words); await desk.click('form button[type=submit]'); };
  const asked = async () => { await tell('ask'); await allow(desk).waitFor(); await allow(phone).waitFor(); await wait(SETTLED_MS); };
  const seen = (page, re) => page.waitForFunction((s) => new RegExp(s).test(document.body.innerText.replace(/\s+/g, " ")), re.source, { timeout: 15000 }).then(() => true, () => false);

  // 1. Both at once. Who is first is the machine's to say, so the check reads what became of it in the conversation. The two answers
  //    race: when one window takes the card away before the other's tap lands, there was no second answer; ask again.
  const LATE = /already answered: it was (allowed|denied)/;
  const WRONG = /The request was not valid/;
  let loser;
  for (let i = 0; i < 5 && !loser; i++) {
    await asked();
    await Promise.all([pressAnswer(allow(desk), 'click', { timeout: 2000 }).catch(() => {}), pressAnswer(deny(phone), 'tap', { timeout: 2000 }).catch(() => {})]);
    await wait(1500);
    for (const page of [desk, phone]) if (LATE.test(await says(page)) || WRONG.test(await says(page))) loser = page;
  }
  check(loser, 'both windows answered one request, and one of them came second');
  if (loser) {
    const words = await says(loser);
    const became = (words.match(/Permission (given|refused)/g) ?? []).pop() === 'Permission given' ? 'allowed' : 'denied';
    check(LATE.exec(words)?.[1] === became, `the second is told what the request became (${became}): "${(LATE.exec(words) ?? WRONG.exec(words) ?? ['nothing'])[0]}"`);
    if (shots) { mkdirSync(shots, { recursive: true }); for (const scheme of ['light', 'dark']) { await loser.emulateMedia({ colorScheme: scheme }); await wait(300); await loser.screenshot({ path: join(shots, `two-windows-late-${scheme}.png`) }); } }
    await go(loser, '#/');
    await wait(800);
    const home = await says(loser);
    check(!LATE.test(home) && !WRONG.test(home), 'and Home does not say it again');
    await go(loser, chat);
  }

  // 1b. t-13484: an agent finishes while nobody looks; looking at it on the phone takes the mark away on the computer. The two pages are
  //     told by hand that they gained or lost the focus, since a test browser gives it to both.
  const NEW = '[data-finished-unseen]';
  const leave = (page) => page.evaluate(() => window.dispatchEvent(new Event('blur')));
  const other = run(['agent', 'start', 'holds', '--cwd', proj]).match(/agent-\d+/)[0];
  for (const page of [desk, phone]) await go(page, '#/');
  await desk.locator(`[data-agent-row$="/${other}"]`).first().waitFor();
  await goPlace(desk, 'Home');
  await wait(1500);
  run(['agent', 'prompt', other, 'hold']);
  check(await desk.locator(NEW).first().waitFor({ timeout: 40000 }).then(() => true, () => false), 'an agent that finished unseen is marked on the computer');
  await go(phone, `#/agent/${encodeURIComponent(`laptop/${other}`)}`);
  await phone.waitForSelector('form textarea');
  await wait(500);
  check(await desk.locator(NEW).count() > 0, 'and still is until the computer is looked at again');
  await leave(phone);
  await wait(1000);
  await desk.evaluate(() => window.dispatchEvent(new Event('focus')));
  check(await desk.locator(NEW).first().waitFor({ state: 'detached', timeout: 5000 }).then(() => true, () => false), 'read on the phone, it is not new on the computer');
  for (const page of [desk, phone]) { await go(page, chat); await page.waitForSelector('form textarea'); }

  // 2. The computer removes the phone.
  await go(desk, '#/device/devices');
  await desk.getByRole('button', { name: /^Remove / }).first().click();
  const question = desk.locator('[role=dialog],[role=alertdialog]').last();
  await question.waitFor();
  check(/end 1 sign-in\./.test(await question.innerText()), 'the question counts the phone sign-in');
  if (shots) await desk.screenshot({ path: join(shots, 'two-windows-remove.png') });
  await question.getByRole('button', { name: 'Remove', exact: true }).click();
  await question.waitFor({ state: 'detached' });
  check(await seen(desk, /1 sign-in ended\./), 'the computer sees the count from the removal answer');
  await phone.locator('.signin__form button[type=submit]').waitFor();
  check(!(await phone.locator('form textarea').count()), 'the removed phone is signed out');
  await phone.reload();
  await phone.locator('.signin__form button[type=submit]').waitFor();
  check(!(await phone.locator('form textarea').count()), 'reload does not bring back its sign-in');
  await go(desk, chat);
  await desk.waitForSelector('form textarea');

  // 3. Signing in again does not restore trust in the removed key.
  await signInPhone();
  await go(phone, chat);
  await phone.waitForSelector('form textarea');
  // The machine is known to refuse this phone (t-19125): its card says so and offers no answer, while the computer's does.
  await tell('ask');
  await allow(desk).waitFor();
  const told = /does not trust this device yet, so it will refuse an answer from here/;
  check(await seen(phone, told), 'the removed phone, signed in again, says why it cannot answer');
  await wait(SETTLED_MS);
  check(await allow(desk).isVisible() && await allow(phone).count() + await deny(phone).count() === 0, 'it offers no Allow and no Deny, while the computer does');
  if (shots) for (const scheme of ['light', 'dark']) { await phone.emulateMedia({ colorScheme: scheme }); await wait(300); await phone.screenshot({ path: join(shots, `two-windows-removed-${scheme}.png`) }); }
  await checkA11y(phone, { include: '.phone', label: 'a request on a removed phone', themes: ['dark', 'light'] });
  check(told.test(await says(phone)), 'and the words stay while the request waits');
  await pressAnswer(allow(desk));
  check(await phone.waitForFunction((t) => !new RegExp(t).test(document.body.innerText.replace(/\s+/g, ' ')), told.source, { timeout: 15000 }).then(() => true, () => false), 'answered on the computer, the phone asks for nothing more');
  check(errors.length === 0, `no page errors${errors.length ? `: ${errors[0]}` : ''}`);
} catch (e) {
  check(false, e.message.split('\n')[0]);
} finally {
  await stack?.close();
}
process.exit(failed ? 1 : 0);
