// A machine's own board with Review and one flow, from take to Accept, over three restarts of the machine and past the
// flow's end, seen by its owner in a browser (t-18367). Real hub and node, fake agents (agora-fake-agent); no account is used.
// - 1. `first` is given to D, reported, its check fails, it goes back, the check passes, R reviews it, the owner returns it, it is given and
//   reviewed again, the owner accepts it. The reason goes with the Return where the board has a box for it.
// - 2. The machine is stopped and started (its agents live on, as after an update) while the check runs (its answer is lost: the task is paused, and Set up again goes on with it); while the review is out;
//   and, with two tasks at once, while a give waits for D, who has the other task. Before and after, the board, the Flow page and Home say the
//   same, and each give reached its agent exactly once.
// - 4. The flow's end comes while D has `second`. The owner sets the flow up again with more time, and the task goes on.
// - 5. That, and the owner's Return, Accept and Stop, are done in a window 390 px wide.
// - The end is a real one: the flow is signed for a minute and a half (`sign({ left })` in flow-stage.mjs).
// - Each check prints `ok` or `FAIL`. Exits 1 if any check failed. Not on Windows (the check is a shell script).
// Needs the normal browser-harness prerequisites. AGORA_TEST_BINARY names the program, AGORA_TEST_WEB a built web folder (else
// apps/web/dist). AGORA_SCREENSHOTS=<dir> saves pictures in both themes.
import { flowStage, flowText, until, flat, sleep } from './flow-stage.mjs';

const s = await flowStage({ name: 'e2e-flow-own', machines: ['desk'], policy: (pid) => `board.local_review = ${pid}\nflow = give_and_check\n` });
const { page, check, tool, say, gate, prompts } = s;
const one = 'e2e own: first', two = 'e2e own: second', three = 'e2e own: third', four = 'e2e own: fourth';
let error;
try {
  const [L, D, R] = [s.start('desk'), s.start('desk'), s.start('desk')];
  await s.roles([['lead', L], ['role', D, 'developer'], ['role', R, 'reviewer']]);
  const desk = s.nodes.get('desk');
  const make = async (title, labels) => (await tool(L, 'task_create', { title, ...(labels ? { labels } : {}) }))?.task_id;
  const restart = async (between) => { desk.away(); await between?.(); await desk.back(); await s.rejoin('desk'); };

  await s.openFlow();
  await page.locator('[data-flow-setup-open]').first().click();
  await s.sign({ text: flowText(1), hours: 4 });
  check(!!(await until(async () => (await page.locator('[data-flow-page]').first().getAttribute('data-flow-page')) === 'enabled', 30000)), 'the flow runs');

  // ---- 1. Take, give, report, a check that fails.
  const t1 = await make(one, ['flow']);
  await s.openBoard();
  await s.moveToDo(one);
  check(!!(await s.holds(L, t1, D)), 'D is given `first`');
  await say('D works on it', t1, one, { board: /^doing · With Developer/, hand: /With Developer/, state: /enabled/ });
  await s.report(D, t1, 'first, first try');
  gate('desk', 'fail');
  check(!!(await s.holds(L, t1, D)), 'the check fails, and D is given it again');
  await say('it went back once', t1, one, { board: /^doing · With Developer 1$/, hand: /With Developer/, state: /enabled/ });

  // ---- 2b. Stopped while the check runs.
  await s.report(D, t1, 'first, second try');
  await say('its check runs', t1, one, { board: /^review/, hand: /Checking/, state: /enabled/ });
  await restart();
  await say('back, the check’s answer is lost', t1, one, { board: /Paused/i, hand: /Paused/i, state: /enabled/, home: /^paused/ });
  await s.shoot('check-lost');
  await page.locator('[data-flow-end="paused"]:visible').getByRole('button', { name: 'Open flow', exact: true }).click();
  await page.locator('[data-flow-change] button').first().click();
  await s.sign({ hours: 4 });
  await sleep(2000);
  gate('desk', 'pass');
  const r1 = await s.reviewOf(L, R, t1, one, 30000);
  if (!r1) { gate('desk', 'pass'); }
  const review1 = r1 || await s.reviewOf(L, R, t1, one, 60000);
  check(!!review1, `set up again, the check runs again and passes: R is given the review${r1 ? '' : ' (after a second answer: an earlier check still stood in the folder)'}`);

  // ---- 2c. Stopped while the review is out.
  const out = { board: /^review · With Reviewer/, hand: /With Reviewer/, state: /enabled/ };
  await say('the review is out', t1, one, out);
  const asked = prompts(R, one);
  await restart();
  await say('back, the review is still out', t1, one, out);
  check(prompts(R, one) === asked && asked === 1, `R was asked once (${asked}, then ${prompts(R, one)})`);
  await s.report(R, review1.task_id, 'first review');
  await say('it waits for the owner', t1, one, { board: /Waiting for your review/, hand: /Waiting for your review/, state: /enabled/ });

  // ---- 5. The owner's decisions in a window 390 px wide.
  const wide = page.viewportSize();
  const phone = async (tab) => {
    await page.setViewportSize({ width: 390, height: 844 });
    await page.goto(`${s.origin}/#/board`);
    const picker = page.locator('[data-phone-board-project]');
    await until(async () => (await picker.count()) > 0 || (await page.locator('[data-phone-board]').count()) > 0, 30000);
    if (await picker.count()) {
      const mineBoard = await picker.locator('option').evaluateAll((o, pid) => o.find((x) => x.value !== pid && x.value.includes(pid))?.value, s.pid);
      if (mineBoard) await picker.selectOption(mineBoard);
    }
    await page.locator(`[data-project-view="${tab}"]`).first().click();
    await sleep(700);
  };
  const column = async (word) => { const c = page.getByRole('tab', { name: new RegExp(`^${word}`) }); if (await c.count()) await c.first().click(); await sleep(400); };
  const desktop = async () => { await page.setViewportSize(wide); await sleep(500); };
  await phone('columns');
  await column('Review');
  await s.shoot('phone-review');
  const wrote = await s.decide(s.cardOf(t1), 'Return to Backlog', 'Name the rows by their number.');
  console.log(`     the reason: ${wrote ? 'written' : 'no box for it on this board'}`);
  check(!!(await s.holds(L, t1, D)), 'on the phone the owner returns it: D is given it again');
  await sleep(4000);
  if (wrote) check(prompts(D, 'Name the rows by their number.') === 1, `with the owner's reason, once (${prompts(D, 'Name the rows by their number.')})`);
  check(prompts(D, one) === 3, `D was asked for \`first\` three times in all (${prompts(D, one)})`);
  await desktop();
  await s.report(D, t1, 'first, third try');
  gate('desk', 'pass');
  const review2 = await s.reviewOf(L, R, t1, one);
  check(!!review2, 'its check passes, and R is given the review again');
  if (review2) await s.report(R, review2.task_id, 'second review');
  await say('it waits for the owner again', t1, one, { board: /Waiting for your review/, hand: /Waiting for your review/, state: /enabled/ });
  await phone('columns');
  await column('Review');
  await s.decide(s.cardOf(t1), 'Accept');
  check(!!(await until(async () => (await s.status(L, t1))?.status === 'done', 30000)), 'on the phone the owner accepts it');
  await desktop();
  await say('it is accepted', t1, one, { board: /^(done|not shown)$/, hand: /^not in hand$/, state: /enabled/ });

  // ---- 2a. Two tasks at once, for a free hand only then: D has the flow's other task as the check fails, so the give waits.
  await s.openFlow();
  await page.locator('[data-flow-change] button').first().click();
  await s.sign({ text: flowText(2), hours: 4 });
  const t3 = await make(three, ['flow']);
  await s.openBoard();
  await s.moveToDo(three);
  check(!!(await s.holds(L, t3, D)), 'D is given `third`');
  await s.report(D, t3, 'third, first try');
  await until(async () => (await s.status(L, t3))?.status === 'review', 20000);
  const t4 = await make(four, ['flow']);
  await s.openBoard();
  await s.moveToDo(four);
  check(!!(await s.holds(L, t4, D)), 'while its check runs, D is given `fourth`');
  gate('desk', 'fail');
  const waits = { board: /Waiting for Developer/, hand: /Waiting for Developer/, state: /enabled/ };
  await say('the check failed, and D is busy', t3, three, waits);

  // ---- 2a. The machine is stopped while the give waits.
  await restart(async () => { console.log('     while the machine is away:'); const gone = await s.read(t3, three); console.log(`       board: ${gone.board}; ${gone.cardText}\n       flow page: ${gone.hand}; Home: ${gone.home.join(' || ') || 'nothing'}`);
    check(/This window does not know which step the flow is at/.test(gone.cardText) && !gone.home.length, 'away, the card says that the window does not know the step, and Home tells nothing');
    await s.openBoard(); await s.shoot('away');
  });
  await say('back, the give still waits', t3, three, waits);
  check(prompts(D, three) === 1, `D was asked for \`third\` once so far (${prompts(D, three)})`);
  check(prompts(D, four) === 1, `and for \`fourth\` once (${prompts(D, four)})`);
  await s.report(D, t4, 'fourth, first try');
  check(!!(await s.holds(L, t3, D)), 'D is free, and is given `third` again');
  await sleep(4000);
  check(prompts(D, three) === 2, `D was asked for \`third\` twice in all (${prompts(D, three)})`);

  await sleep(1500);
  gate('desk', 'pass'); // the check of `fourth`
  const review5 = await s.reviewOf(L, R, t4, four);
  check(!!review5, 'the check of `fourth` passes, and R is given its review');
  if (review5) await s.report(R, review5.task_id, 'fourth reviewed');
  await until(async () => (await s.read(t4, four)).board.includes('Waiting for your review'), 30000);
  await s.openBoard();
  await s.decide(s.cardOf(t4), 'Accept');
  check(!!(await until(async () => (await s.status(L, t4))?.status === 'done', 30000)), 'the owner accepts `fourth`');
  await s.report(D, t3, 'third, second try');
  await sleep(1500);
  gate('desk', 'pass');
  const review4 = await s.reviewOf(L, R, t3, three);
  check(!!review4, 'its check passes, and R is given the review');
  if (review4) await s.report(R, review4.task_id, 'third reviewed');
  await until(async () => (await s.read(t3, three)).board.includes('Waiting for your review'), 30000);
  await s.openBoard();
  await s.decide(s.cardOf(t3), 'Accept');
  check(!!(await until(async () => (await s.status(L, t3))?.status === 'done', 30000)), 'the owner accepts it');

  // ---- 4. The flow's end comes while D has `second`.
  await s.openFlow();
  await page.locator('[data-flow-change] button').first().click();
  await s.sign({ text: flowText(1), left: 1.5 });
  const t2 = await make(two, ['flow']);
  await s.openBoard();
  await s.moveToDo(two);
  check(!!(await s.holds(L, t2, D)), 'D is given `second`, with a minute of the flow left');
  await sleep(60000);
  await say('the flow’s time ran out', t2, two, { board: /^doing/, hand: /./, state: /expired/, home: /^over/ }, 90000);
  await s.shoot('over');
  // D reports into a flow that has ended: nothing is lost by it.
  await s.report(D, t2, 'second, first try');
  await sleep(3000);
  console.log('     reported after the end:');
  const ended = await s.read(t2, two);
  console.log(`       board: ${ended.board} | flow page (${ended.state}): ${ended.hand.slice(0, 160)} | Home: ${ended.home.join(' || ')}`);
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto(`${s.origin}/#/`);
  const over = page.locator('[data-flow-end="over"]:visible').first();
  check(await over.waitFor({ timeout: 90000 }).then(() => true, () => false), 'the phone’s Home says that the flow has ended');
  await over.getByRole('button', { name: 'Open flow', exact: true }).click();
  await page.locator('[data-phone-flow] [data-flow-page]').first().waitFor();
  await s.shoot('phone-over');
  await page.locator('[data-flow-change] button').first().click();
  await s.shoot('phone-setup');
  await s.sign({ hours: 4 });
  gate('desk', 'pass');
  const review3 = await s.reviewOf(L, R, t2, two);
  check(!!review3, 'set up again on the phone, the task goes on: its check runs and R is given the review');
  await desktop();
  await say('it goes on', t2, two, { board: /^review · With Reviewer/, hand: /With Reviewer/, state: /enabled/ });
  check(prompts(D, two) === 1, `D was asked for \`second\` once (${prompts(D, two)})`);

  // ---- 5 again: Stop for this task, then the flow's own Stop, on the phone.
  await phone('columns');
  await column('Review');
  await s.cardOf(t2).getByRole('button', { name: /^Details for / }).first().click();
  const stopTask = page.getByRole('dialog').locator('[data-flow-stop="task"]');
  check(await stopTask.first().waitFor({ timeout: 15000 }).then(() => true, () => false), 'the phone offers Stop for this task in the details');
  await s.shoot('phone-details');
  await stopTask.first().click();
  await page.getByRole('dialog').getByRole('button', { name: /^Stop/ }).last().click();
  await sleep(1500);
  await s.clear();
  await desktop();
  await say('the task is out of the flow', t2, two, { board: /^review$/, hand: /^not in hand$/, state: /enabled/ });
  await phone('flow');
  await page.locator('[data-flow-stop]').first().click();
  await page.getByRole('dialog').getByRole('button', { name: /^Stop/ }).last().click();
  check(!!(await until(async () => (await page.locator('[data-flow-page]').first().getAttribute('data-flow-page')) === 'stopped', 30000)), 'and stops the flow on the phone');
  await desktop();
} catch (e) { error = e; await s.shoot('error').catch(() => {}); console.log(`     at: ${flat(await page.locator('body').innerText().catch(() => '')).slice(0, 500)}`); }
await s.finish(error);
