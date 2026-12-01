// ADR-0089 decision 4: a real browser reads older ACP chat entries from the node in pages.
// Run against the disposable stack in browser-harness.mjs, never a remote hub.
import assert from 'node:assert/strict';
import { writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { startStack } from './browser-harness.mjs';

assert.ok(!process.env.AGORA_REMOTE_ORIGIN, 'chat history requires a throw-away local hub');

// Each prompt and its fake ACP echo stay below the per-entry cap. Together they exceed
// the node's 256 KiB live ring and one 256 KiB history page, without reaching the UI's row limit.
const turns = 40;
const marker = (n) => 'History fixture turn ' + String(n).padStart(2, '0');
const body = (n) => marker(n) + '\n\n' + 'page fixture data '.repeat(450);
const markerPattern = /History fixture turn \d{2}/;

let stack;
try {
  stack = await startStack();
  const { page, run, home, bin, proj, origin } = stack;
  page.setDefaultTimeout(15000);
  const fake = join(dirname(bin), 'agora-fake-agent' + (process.platform === 'win32' ? '.exe' : ''));
  const manifest = 'kind = "fake-history"\ndisplay_name = "Fake history agent"\nversion = "1"\nmin_engine = 1\n'
    + '[structured]\nacp = { argv = ' + JSON.stringify([fake, '--acp']) + ' }\n';
  writeFileSync(join(home, 'manifests', 'fake-history.toml'), manifest);

  const log = page.getByRole('log');
  const composer = page.locator('form textarea');
  const history = page.getByRole('button', { name: 'Load earlier messages', exact: true });
  const messages = log.locator('[data-role="user"], [data-role="agent"]');
  const marked = (label) => messages.filter({ hasText: label });
  const allMarkers = () => messages.filter({ hasText: markerPattern });
  const rendered = async (label) => {
    await marked(label).nth(1).waitFor();
    assert.equal(await marked(label).count(), 2, 'one user prompt and one ACP echo for ' + label);
  };
  const open = async () => {
    const output = run(['agent', 'start', 'fake-history', '--cwd', proj]);
    const id = /agent-\d+/.exec(output)?.[0];
    assert.ok(id, output);
    await page.goto(origin + '/#/agent/' + encodeURIComponent('laptop/' + id));
    await page.reload();
    await composer.waitFor();
  };
  const send = async (text) => {
    await composer.fill(text);
    await page.getByRole('button', { name: 'Send', exact: true }).click();
  };
  const position = (locator) => locator.evaluate((element) => {
    const frame = element.closest('[role=log]');
    const top = element.getBoundingClientRect().top - frame.getBoundingClientRect().top;
    return { top, height: frame.clientHeight };
  });

  let shortFailure;
  try {
    await open();
    const short = 'Short history fixture';
    await send(short);
    await rendered(short);
    await page.reload();
    await rendered(short);
    assert.equal(await history.count(), 0, 'a short conversation has no history button');
    console.log('ok  a short conversation has no history button');
  } catch (error) {
    shortFailure = error;
    console.error('FAIL short conversation: ' + error.message);
  }

  await open();
  for (let n = 1; n <= turns; n++) {
    await send(body(n));
    await rendered(marker(n));
  }
  await page.reload();
  await rendered(marker(turns));
  assert.equal(await marked(marker(1)).count(), 0, 'oldest turn is outside the live snapshot');
  console.log('ok  reloading shows the newest turn and excludes the oldest');

  await history.waitFor();
  let pages = 0;
  while (await history.count()) {
    assert.ok(++pages <= 6, 'history must reach the start of the transcript');
    await history.scrollIntoViewIfNeeded();
    const before = await allMarkers().count();
    const top = (await allMarkers().first().innerText()).match(markerPattern)?.[0];
    assert.ok(top);
    await allMarkers().first().evaluate(element => element.setAttribute('data-history-fixture-anchor', ''));
    const anchor = log.locator('[data-history-fixture-anchor]');
    const old = await position(anchor);
    assert.ok(old.top >= 0 && old.top < old.height, 'the anchor is in the reading viewport');
    await history.click();
    await page.waitForFunction(({ previous }) => {
      const text = document.querySelector('[role=log]')?.innerText ?? '';
      return (text.match(/History fixture turn \d{2}/g)?.length ?? 0) > previous;
    }, { previous: before });
    await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
    const after = await position(anchor);
    assert.ok(Math.abs(after.top - old.top) <= 4, 'loading earlier entries moved the reading anchor');
    await anchor.evaluate(element => element.removeAttribute('data-history-fixture-anchor'));
    const first = (await allMarkers().first().innerText()).match(markerPattern)?.[0];
    assert.ok(first < top, 'loaded entries appear above the old page');
  }
  assert.ok(pages >= 2, 'the long conversation exercises more than one page');
  await rendered(marker(1));
  assert.deepEqual((await allMarkers().allTextContents()).map(text => text.match(markerPattern)?.[0]),
    Array.from({ length: turns }, (_, n) => [marker(n + 1), marker(n + 1)]).flat(),
    'all turns appear once in order');
  console.log('ok  loaded ' + pages + ' older pages above the reading anchor and reached the start');

  assert.deepEqual(stack.errors, []);
  if (shortFailure) throw shortFailure;
} finally {
  await stack?.close();
}
