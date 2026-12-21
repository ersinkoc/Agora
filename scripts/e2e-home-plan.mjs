// t-12306 (ADR-0161 Amendment A): an agent's plan on Home's Working card, from the agent to the window. A chat agent (the fake ACP one)
// reports a plan of five steps with two done: its card draws the line at two fifths with "2 of 5" beside it, then "3 of 5" when the agent
// reports one more, inside the card. When its turn is stopped the line goes with the card. Nothing is drawn before it reports a plan.
// See browser-harness.mjs for prerequisites.
import assert from 'node:assert/strict';
import { dirname, join } from 'node:path';
import { root, startStack } from './browser-harness.mjs';

const fake = join(dirname(process.env.AGORA_TEST_BINARY ?? process.env.AGORA_PERF_BIN ?? join(root, 'target/debug/agora')), `agora-fake-agent${process.platform === 'win32' ? '.exe' : ''}`);
const stack = await startStack({ groupBy: 'project', manifests: {
  'planning.toml': `kind = "planning-agent"\ndisplay_name = "Planning agent"\nversion = "1"\nmin_engine = 47\n[structured]\nacp = { argv = ${JSON.stringify([fake, '--acp'])} }\n`,
} });
try {
  const { page, errors, proj, run } = stack;
  page.setDefaultTimeout(20_000);
  const id = run(['agent', 'start', 'planning-agent', '--cwd', proj]).match(/agent-\d+/)?.[0];
  assert.ok(id, 'the chat agent starts');
  const go = (hash) => page.evaluate((h) => { window.location.hash = h; }, hash);
  const agent = `#/agent/${encodeURIComponent(`laptop/${id}`)}`;
  const send = async (text) => {
    await go(agent);
    await page.locator('form textarea').fill(text);
    await page.locator('form [data-send]').click();
    // Left before the box let the words go, the page keeps them as a draft, and a box with words offers Send, not Stop.
    await page.waitForFunction(() => document.querySelector('form textarea')?.value === '');
  };
  const plan = page.locator('main[data-place="home"] [data-working-card] .tile__plan');

  await send('slow-plan');
  await go('#/home/overview');
  for (const done of [2, 3]) {
    await plan.filter({ hasText: `${done} of 5` }).waitFor();
    // The line moves to its new place in 320 ms; read it once it stands there.
    await page.waitForFunction((want) => {
      const bar = document.querySelector('.tile__plan-bar')?.getBoundingClientRect(), filled = document.querySelector('.tile__plan-done')?.getBoundingClientRect();
      return bar && filled && Math.abs(filled.width / bar.width - want) < 0.02;
    }, done / 5);
    assert.equal(await plan.getAttribute('aria-label'), `Plan: ${done} of 5 steps done`);
    const inside = await plan.evaluate((p) => { const r = p.getBoundingClientRect(), card = p.closest('.tile').getBoundingClientRect(); return r.left >= card.left && r.right <= card.right && r.bottom <= card.bottom; });
    assert.ok(inside, `${done} of 5: the line stays inside its card`);
    console.log(`ok  the Working card says ${done} of 5`);
  }
  await go(agent);
  await page.locator('form [data-stop-turn]').click();
  await page.locator('form [data-send]').waitFor();
  await go('#/home/overview');
  await plan.waitFor({ state: 'detached' });
  console.log('ok  the line goes when the turn ends');
  assert.deepEqual(errors, [], 'no page error');
} finally {
  await stack.close();
}
