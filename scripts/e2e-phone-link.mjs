// t-13424: what a phone does to a person's words and place, in a chat and in a task. F518530: its link breaks while a message is on its way. The phone's page reaches the hub through this script's own
// relay, which can keep back what the hub says (a train's tunnel) and then cut the connection. The message arrived, the word that it did
// not: the phone says it may have arrived, and the same message sent again reaches the agent once, not twice. A desktop window on the
// same hub, whose link never broke, is asked how often the agent got it. Only agora-fake-agent. See browser-harness.mjs for prerequisites;
// E2E_ENGINE=webkit runs it as an iPhone's engine.
import net from 'node:net';
import { pressAnswer } from './e2e-frame.mjs';
import { join } from 'node:path';
import { checkA11y, collectPageErrors, startStack } from './browser-harness.mjs';
import { meshRelay } from './mesh-relay.mjs';

const webkit = process.env.E2E_ENGINE === 'webkit';
let passed = 0;
let failed = 0;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (ok) passed++; else failed++; };
const wait = (ms) => new Promise((r) => { setTimeout(r, ms); });

/** A relay to the hub on `port`. `keepBack`: nothing the hub says passes; `cut()` ends every connection and refuses new ones. */
async function relay(port) {
  const link = { keepBack: false, down: false, socks: new Set() };
  const server = net.createServer((phone) => {
    if (link.down) { phone.destroy(); return; }
    const hub = net.connect(port, '127.0.0.1');
    phone.on('data', (d) => hub.write(d));
    hub.on('data', (d) => { if (!link.keepBack) phone.write(d); });
    for (const [a, b] of [[phone, hub], [hub, phone]]) {
      link.socks.add(a);
      a.on('error', () => {});
      // What was said before the end goes out before the end does (the hub closes after each answer).
      a.on('end', () => { if (!(a === hub && link.keepBack)) b.end(); });
      a.on('close', (broken) => { link.socks.delete(a); if (broken || link.down) b.destroy(); });
    }
  });
  await new Promise((r) => { server.listen(0, '127.0.0.1', r); });
  link.port = server.address().port;
  link.cut = () => { link.down = true; for (const s of link.socks) s.destroy(); };
  link.mend = () => { link.keepBack = false; link.down = false; };
  link.close = () => { link.cut(); server.close(); };
  return link;
}

let stack;
let link;
try {
  stack = await startStack({ viewport: { width: 1280, height: 860 }, meshRelay: true });
  const { page: desk, start, origin, run, work, proj, errors } = stack;
  await start('Fake chat agent');
  const chat = new URL(desk.url()).hash;
  await desk.waitForSelector('form textarea');

  link = await relay(Number(new URL(origin).port));
  const at = `https://localhost:${link.port}`;
  const context = await desk.context().browser().newContext({ ignoreHTTPSErrors: true, viewport: { width: 390, height: 844 }, hasTouch: true, ...(webkit ? {} : { isMobile: true }) });
  const phone = await context.newPage();
  phone.setDefaultTimeout(20000);
  collectPageErrors(phone, errors, webkit);
  // Its own address, so its own sign-in and its own device.
  await phone.goto(`${at}/`);
  await phone.waitForSelector('button[type=submit]');
  const code = run(['hub', 'login', '--hub-dir', join(work, 'hub')]).match(/app: (\S+) \(/)[1];
  for (let i = 0; i < 20 && (await phone.inputValue('input')) !== code; i++) { await phone.fill('input', code); await wait(150); }
  await phone.tap('button[type=submit]');
  await phone.waitForSelector('.phone__bottom');
  // Trusted on the machine by the command the phone shows, so that its answers to requests count.
  await phone.evaluate(() => { window.location.hash = '#/device/devices'; });
  const trust = (await phone.locator('.codebox').first().innerText()).trim().split(/\s+/);
  run(['node', 'trust', trust[3], trust[4]]);
  await phone.evaluate((h) => { window.location.hash = h; }, chat);

  const box = phone.locator('form textarea');
  const send = phone.locator('form button[type=submit]');
  const said = () => phone.locator('form').first().evaluate((f) => f.parentElement.innerText.replace(/\s+/g, ' '));
  // How often the agent was given these words: the fake agent's echoes ("Agent: ...") in the conversation on the desktop window.
  const told = ([w, n]) => document.body.innerText.replace(/\s+/g, ' ').split(`Agent: ${w}`).length - 1 >= n;
  const given = (words) => desk.evaluate((w) => document.body.innerText.replace(/\s+/g, ' ').split(`Agent: ${w}`).length - 1, words);
  await box.waitFor();

  await box.tap();
  await box.fill('water the plants');
  link.keepBack = true;
  await send.tap();
  await desk.waitForFunction(told, ['water the plants', 1], { timeout: 20000 });
  check((await box.inputValue()) === 'water the plants', 'the agent has the message, the phone has heard nothing and keeps the words');
  const waiting = phone.locator('form [data-send-wait]');
  await phone.getByText('Waiting for delivery confirmation…').waitFor({ timeout: 5000 });
  check(await send.isDisabled() && await box.inputValue() === 'water the plants', 'while the answer is held the phone explains the wait and keeps the text');
  link.cut();
  await phone.waitForFunction(() => /No answer came back/.test(document.body.innerText), null, { timeout: 20000 }).then(
    () => check(true, 'the link breaks: the phone says the message may have arrived'),
    async () => check(false, `the link breaks: the phone says the message may have arrived (it says: ${(await said()).slice(0, 300)})`));
  check(/^No answer came back/.test(await waiting.textContent()), 'the unanswered notice replaces the wait');
  link.mend();
  await phone.waitForFunction(told, ['water the plants', 1], { timeout: 30000 });
  check((await box.inputValue()) === 'water the plants', 'the link is back: the conversation shows the message, the box still holds it');
  await send.tap();
  await phone.waitForFunction(() => document.querySelector('form textarea')?.value === '', null, { timeout: 20000 });
  await wait(1500);
  check((await given('water the plants')) === 1, `sent again as it is, the agent got it once (${await given('water the plants')})`);
  await box.fill('water the plants');
  await send.tap();
  await desk.waitForFunction(told, ['water the plants', 2], { timeout: 20000 }).then(
    () => check(true, 'the same words written anew are a new message'), () => check(false, 'the same words written anew are a new message'));
  await phone.waitForFunction(() => document.querySelector('form textarea')?.value === '', null, { timeout: 20000 });

  // F518531: the phone drops the page while the person is elsewhere, and loads it again when they come back.
  await box.fill('half a thought');
  await phone.reload();
  await box.waitFor();
  await wait(1000);
  check((await box.inputValue()) === 'half a thought', `the page was loaded again: the typed words are still there ("${await box.inputValue()}")`);
  await box.fill('feed the cat');
  link.keepBack = true;
  await send.tap();
  await desk.waitForFunction(told, ['feed the cat', 1], { timeout: 20000 });
  // The page goes with the answer still on its way; the link is whole again when the phone loads it.
  const again = phone.reload({ waitUntil: 'commit' }).catch(() => {});
  await wait(300);
  link.cut();
  link.mend();
  await again;
  await phone.goto(phone.url()).catch(() => {});
  await box.waitFor();
  await phone.waitForFunction(() => /No answer came back/.test(document.body.innerText), null, { timeout: 20000 }).catch(() => {});
  check((await box.inputValue()) === 'feed the cat' && /No answer came back/.test(await phone.evaluate(() => document.body.innerText)), 'loaded again before the answer: the message is there with a line that it may have arrived');
  await send.tap();
  await phone.waitForFunction(() => document.querySelector('form textarea')?.value === '', null, { timeout: 20000 }).catch(() => {});
  await wait(1500);
  check((await given('feed the cat')) === 1, `sent again after the reload, the agent got it once (${await given('feed the cat')})`);

  // F518533: an answer to a request, given just as the link breaks. The machine's list of open requests says what became of it.
  await box.fill('ask');
  await send.tap();
  const allow = phone.getByRole('button', { name: 'Allow', exact: true }).last();
  await allow.waitFor();
  await wait(1500);
  link.keepBack = true;
  await pressAnswer(allow, 'tap');
  await desk.waitForFunction(() => ![...document.querySelectorAll('button')].some((b) => b.textContent === 'Allow'), null, { timeout: 20000 });
  link.cut();
  const words = () => phone.evaluate(() => document.body.innerText);
  await phone.waitForFunction(() => /your answer may have arrived/.test(document.body.innerText), null, { timeout: 20000 }).catch(() => {});
  check(/your answer may have arrived/.test(await words()) && !/did not go through/.test(await words()), 'the link breaks under an answer: the phone says it may have arrived');
  link.mend();
  await phone.waitForFunction(() => !/your answer may have arrived|did not go through/.test(document.body.innerText) && ![...document.querySelectorAll('button')].some((b) => b.textContent === 'Allow'), null, { timeout: 30000 }).then(
    () => check(true, 'the link is back: the request is gone, and so is that line'), async () => check(false, `the link is back: the request is gone, and so is that line (${(await words()).slice(0, 300)})`));

  // F518532: Files fill the screen, so the phone's Back closes them and stays with the agent.
  await phone.evaluate(() => { window.location.hash = '#/agents'; });
  await wait(300);
  await phone.evaluate((h) => { window.location.hash = h; }, chat);
  await phone.locator('.phone-tools').getByRole('button', { name: 'Files' }).tap();
  await phone.waitForSelector('[role=dialog]');
  await phone.goBack();
  await phone.waitForSelector('[role=dialog]', { state: 'detached', timeout: 5000 }).catch(() => {});
  check((await phone.locator('[role=dialog]').count()) === 0 && (await phone.evaluate(() => window.location.hash)) === chat, "the phone's Back closes Files and stays with the agent");
  // F518534: so it is for whatever is open over a page.
  await phone.evaluate(() => { window.location.hash = '#/agents'; });
  for (const [name, role] of [['Start an agent', 'dialog'], ['Search', 'dialog']]) {
    await phone.locator('.phone').getByRole('button', { name, exact: true }).first().tap();
    await phone.waitForSelector(`[role=${role}]`);
    await wait(300);
    await phone.goBack();
    await phone.waitForSelector(`[role=${role}]`, { state: 'detached', timeout: 5000 }).catch(() => {});
    check((await phone.locator(`[role=${role}]`).count()) === 0 && (await phone.evaluate(() => window.location.hash)) === '#/agents', `the phone's Back closes "${name}" and stays with the agents`);
  }
  // The words of a task over a page the phone dropped: typed, on their way, and an edit. A project on two machines is on the hub's
  // board, where a person adds tasks.
  await stack.addNode({ id: 'desk', project: proj, hostname: 'desk' });
  const maker = run(['agent', 'start', 'shell', '--cwd', proj]).match(/agent-\d+/)[0];
  const mesh = await meshRelay(stack.bin, stack.home, maker, 'phone-link-seed');
  // The hub's board takes the agent's task once it has heard of the agent, a moment after its start.
  let made;
  for (let i = 0; i < 40; i++) {
    made = await mesh.tool('task_create', { title: 'Write the release notes' });
    if (made.error?.error?.code !== 'agent.not_found') break;
    await wait(500);
  }
  mesh.close();
  if (made.error || made.rpcError) throw new Error('seed task: ' + JSON.stringify(made));
  await phone.evaluate(() => { window.location.hash = '#/board'; });
  const add = phone.locator('[data-phone-board-top]').getByRole('button', { name: 'Add task', exact: true }).first();
  await add.waitFor();
  const board = await phone.evaluate(() => window.location.hash);
  const form = phone.locator('[data-board-task-dialog] form');
  const title = form.locator('input').first();
  const back = async () => { await phone.reload(); await phone.evaluate((h) => { window.location.hash = h; }, board); await add.waitFor(); await wait(500); await add.tap(); await form.waitFor(); };
  const named = (words) => phone.locator('[data-task-id]', { hasText: words }).count();
  await add.tap();
  await title.fill('Feed the birds');
  await back();
  check((await title.inputValue()) === 'Feed the birds', `the page was dropped with a new task half written: Add task has the words again ("${await title.inputValue()}")`);
  await form.getByRole('button', { name: 'Cancel', exact: true }).tap();
  // Closing takes the dialog's own step out of the page's history; a reload in the middle of that is stopped by the browser.
  await form.waitFor({ state: 'detached' });
  await wait(500);
  await back();
  check((await title.inputValue()) === '', 'after Cancel nothing comes back');
  await title.fill('Sweep the yard');
  link.keepBack = true;
  await form.locator('button[type=submit]').tap();
  await wait(1500);
  const dropped = phone.reload({ waitUntil: 'commit' }).catch(() => {});
  await wait(300);
  link.cut();
  link.mend();
  await dropped;
  await phone.goto(phone.url()).catch(() => {});
  await back();
  check((await title.inputValue()) === 'Sweep the yard' && /may already be saved/.test(await form.innerText()), 'dropped while Add task waited for its answer: the words are there and say that the task may be on the board');
  if (await title.inputValue()) {
    await form.locator('button[type=submit]').tap();
    await form.waitFor({ state: 'detached' });
  }
  await wait(1500);
  check((await named('Sweep the yard')) === 1, `sent again, the task is on the board once (${await named('Sweep the yard')})`);
  await back();
  check((await title.inputValue()) === '', 'and it is not offered again');
  // The board's Show: its sheet is a dialog a person can read and use in both themes.
  await form.getByRole('button', { name: 'Cancel', exact: true }).tap();
  await form.waitFor({ state: 'detached' });
  await wait(500);
  await phone.locator('[data-phone-board-show]').tap();
  await phone.locator('[data-phone-board-sheet]').waitFor();
  await wait(400);
  await checkA11y(phone, { include: '[data-phone-board-sheet]', label: "the phone board's Show", themes: ['light', 'dark'] });
  check(errors.length === 0, `no page errors (${errors.join(' | ')})`);
} catch (e) {
  console.error('FAIL', e);
  failed++;
} finally {
  link?.close();
  await stack?.close?.();
}
console.log(`${passed} passed, ${failed} failed`);
process.exit(failed ? 1 : 0);
