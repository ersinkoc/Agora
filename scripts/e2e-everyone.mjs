// ADR-0192. Disposable local hub, two separate projects, fake agents only.
// As for e2e-team-chat-post.mjs, build the binary, fake agent and web window first.
import './own-git.mjs';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { checkA11y, startStack } from './browser-harness.mjs';
import { meshRelay } from './mesh-relay.mjs';
import { goPlace } from './e2e-frame.mjs';

assert(!process.env.AGORA_REMOTE_ORIGIN, 'Use a disposable local stack');
const stack = await startStack({ meshRelay: true });
const clients = [];
try {
  const { page, run, bin, home, proj, origin, env, work } = stack;
  page.setDefaultTimeout(15000);
  const other = join(work, 'other');
  mkdirSync(other);
  for (const args of [['init', '-q', '-b', 'main'], ['commit', '-q', '--allow-empty', '-m', 'other']]) {
    execFileSync('git', ['-C', other, ...args], { env });
  }
  for (const dir of [proj, other]) {
    const id = run(['agent', 'start', 'shell', '--cwd', dir]).match(/agent-\d+/)?.[0];
    assert(id);
    clients.push(await meshRelay(bin, home, id, 'e2e-everyone'));
  }
  await page.goto(origin + '/#/');
  const room = page.locator('[data-everyone]');
  async function open() {
    await goPlace(page, 'Team chat');
    await page.locator('aside.shell-side').getByRole('button', { name: 'Everyone', exact: true }).click();
    await room.waitFor();
  }
  await open();
  const projects = room.locator('[data-dimension=projectIds]');
  await projects.nth(1).waitFor();
  const reach = room.locator('header [data-reach]');
  assert.match(await reach.innerText(), /2.*1/);
  await projects.first().click();
  assert.match(await reach.innerText(), /1.*1/);
  await projects.nth(1).click();
  assert.match(await reach.innerText(), /2.*1/);
  assert.equal(await room.locator('input').isChecked(), false);
  assert.equal(await room.locator('select').inputValue(), '60');
  // The text survives a room switch, while the broadcast choices start afresh.
  await room.locator('textarea').fill('Unsent words');
  await room.locator('input[type=checkbox]').check();
  await page.locator('aside.shell-side [data-chat-room]').first().click();
  await open();
  // The room puts the kept words back right after its first draw (measured: 6 ms), so the box may be empty for a moment.
  await page.waitForFunction(() => document.querySelector('[data-everyone] textarea')?.value === 'Unsent words', null, { timeout: 5000 })
    .catch(async () => assert.fail('the unsent words did not come back: ' + JSON.stringify(await room.locator('textarea').inputValue())));
  assert.equal(await room.locator('input[type=checkbox]').isChecked(), false);
  assert.equal(await room.locator('select').inputValue(), '60');
  assert.equal(await projects.first().getAttribute('aria-pressed'), 'false');
  await room.locator('textarea').fill('');
  const body = 'Two project test · ğ';
  await room.locator('textarea').fill(body);
  await room.locator('button[type=submit]').click();
  const sent = room.locator('article').filter({ hasText: body });
  await sent.waitFor();
  assert.match(await room.locator('footer [role=status]').innerText(), /2.*0/);
  for (const client of clients) {
    const inbox = await client.tool('inbox');
    assert(Array.isArray(inbox));
    const copies = inbox.filter(m => m.body === '[#all] ' + body);
    assert.equal(copies.length, 1);
    assert.equal(copies[0].provenance.kind, 'person');
  }
  await page.reload();
  await open();
  await sent.waitFor();
  assert.equal(await sent.count(), 1);
  console.log('ok  Everyone reaches two projects once, retained after reload');
  await checkA11y(page, { include: '[data-everyone]', label: 'the Everyone room with a sent message', themes: ['dark', 'light'] });
  // t-10734: a second message within the minute is refused, and the room says the limit and when to try again (the hub's
  // retry_after_s, about a minute here).
  await room.locator('textarea').fill('A second one too soon');
  await room.locator('button[type=submit]').click();
  const status = room.locator('footer [role=status]');
  await status.filter({ hasText: 'once a minute' }).waitFor();
  assert.match(await status.innerText(), /^You can message everyone once a minute and 6 times an hour\. Try again in (\d+ seconds|one minute)\.$/);
  assert.equal(await room.locator('textarea').inputValue(), 'A second one too soon');
  await checkA11y(page, { include: '[data-everyone]', label: 'the Everyone room refusing a second message', themes: ['dark', 'light'] });
  const shots = process.env.E2E_SHOTS ?? work;
  for (const colorScheme of ['dark', 'light']) {
    await page.emulateMedia({ colorScheme });
    await room.locator('form').screenshot({ path: join(shots, `everyone-rate-${colorScheme}.png`) });
  }
  console.log(`ok  a refused message to everyone says when to try again (screens in ${shots})`);
} finally {
  for (const client of clients) client.close();
  await stack.close();
}
