// A flow on the board that two machines share, while one of them goes away with a task in its agent's hands and comes back (t-18367), seen by
// the owner in a browser. Real hub and nodes, fake agents (agora-fake-agent); no account is used. L leads and R reviews on `desk`, D develops
// on `lap`.
// - `lap` goes away (its agents live on, as after an update) while D holds the task. What the owner reads meanwhile is true: the task is still
//   with D, and D's machine is said to be offline. Nothing is given a second time.
// - `lap` goes away again while its check runs (the answer is lost: the task is paused, Needs you tells it, and Set up again goes on with
//   it), before the owner returns the task, and before a new task is put in To do. No page says that an agent works on what none holds,
//   and each give reaches its agent once, when the machine is back.
// - Each check prints `ok` or `FAIL`. Exits 1 if any check failed. Not on Windows (the check is a shell script).
// Needs the normal browser-harness prerequisites. AGORA_TEST_BINARY names the program, AGORA_TEST_WEB a built web folder (else
// apps/web/dist). AGORA_SCREENSHOTS=<dir> saves pictures in both themes.
import { flowStage, flowText, until, flat, sleep } from './flow-stage.mjs';

const s = await flowStage({ name: 'e2e-flow-away', machines: ['desk', 'lap'], policy: () => 'flow = give_and_check\n' });
const { page, check, tool, say, gate, prompts } = s;
const one = 'e2e away: first', two = 'e2e away: second';
let error;
try {
  const [L, R] = [s.start('desk'), s.start('desk')];
  const D = s.start('lap');
  await s.roles([['lead', L], ['role', D, 'developer'], ['role', R, 'reviewer']]);
  const lap = s.nodes.get('lap');
  const make = async (title) => (await tool(L, 'task_create', { title, labels: ['flow'] }))?.task_id;
  const told = async (what, id, title) => {
    const r = await s.read(id, title);
    console.log(`     ${what}:\n       card: ${r.cardText}\n       flow page (${r.state}): ${r.hand}\n       Home: ${r.home.join(' || ') || 'nothing'}`);
    return r;
  };

  await s.openFlow();
  await page.locator('[data-flow-setup-open]').first().click();
  await s.sign({ text: flowText(1), hours: 4 });
  const t1 = await make(one);
  await s.openBoard();
  await s.moveToDo(one);
  check(!!(await s.holds(L, t1, D)), 'D is given `first`');
  const held = { board: /^doing · With Developer/, hand: /With Developer/, state: /enabled/ };
  await say('D works on it', t1, one, held);

  // ---- Away while D holds the task.
  lap.away();
  await sleep(5000);
  let r = await told('lap is away, D holds the task', t1, one);
  check(/Offline/.test(r.cardText), 'the card says that D’s machine is offline');
  await s.openBoard(); await s.shoot('held');
  await sleep(20000);
  check((await s.status(L, t1))?.owner === D, 'the task is still D’s');
  await lap.back(); await s.rejoin('lap');
  await say('lap is back', t1, one, held);
  await sleep(4000);
  check(prompts(D, one) === 1, `D was asked for \`first\` once (${prompts(D, one)})`);

  // ---- Away while the check runs there.
  await s.report(D, t1, 'first, first try');
  await say('its check runs on lap', t1, one, { board: /^review · Checking/, hand: /Checking/, state: /enabled/ });
  lap.away();
  await sleep(5000);
  r = await told('lap is away, its check was running', t1, one);
  await s.openBoard(); await s.shoot('checking');
  await lap.back(); await s.rejoin('lap');
  await sleep(5000);
  r = await told('lap is back', t1, one);
  gate('lap', 'pass');
  if (/paused/i.test(r.hand)) {
    check(r.home.length === 1, 'the check’s answer is lost: the task is paused, and Needs you tells it');
    await s.openFlow();
    await page.locator('[data-flow-change] button').first().click();
    await s.sign({ hours: 4 });
  }
  const review1 = await s.reviewOf(L, R, t1, one);
  check(!!review1, 'the check runs again and passes: R is given the review');
  if (review1) await s.report(R, review1.task_id, 'first reviewed');
  await say('it waits for the owner', t1, one, { board: /Waiting for your review/, hand: /Waiting for your review/, state: /enabled/ });

  // ---- Returned while D's machine is away: the give waits for it.
  lap.away();
  await sleep(5000);
  await s.openBoard();
  const wrote = await s.decide(s.cardOf(t1), 'Return to Backlog', 'Name the rows by their number.');
  check(wrote, 'the Return takes the owner’s reason');
  await sleep(8000);
  r = await told('returned while lap is away', t1, one);
  check(!/With Developer/.test(r.board) && !/With Developer/.test(r.hand), 'nobody is said to work on it');
  await s.openBoard(); await s.shoot('returned');
  await lap.back(); await s.rejoin('lap');
  check(!!(await s.holds(L, t1, D, 120000)), 'lap is back: D is given it again');
  await sleep(4000);
  check(prompts(D, 'Name the rows by their number.') === 1, `with the owner’s reason, once (${prompts(D, 'Name the rows by their number.')})`);
  check(prompts(D, one) === 2, `D was asked for \`first\` twice in all (${prompts(D, one)})`);
  await say('it is worked on again', t1, one, held);
  await s.report(D, t1, 'first, second try');
  await sleep(1500);
  gate('lap', 'pass');
  const review2 = await s.reviewOf(L, R, t1, one);
  check(!!review2, 'its check passes, and R is given the review again');
  if (review2) await s.report(R, review2.task_id, 'second review');
  await until(async () => (await s.read(t1, one)).board.includes('Waiting for your review'), 30000);
  await s.openBoard();
  await s.decide(s.cardOf(t1), 'Accept');
  check(!!(await until(async () => (await s.status(L, t1))?.status === 'done', 30000)), 'the owner accepts it');

  // ---- A new task while D's machine is away: it waits in To do, and is given when the machine is back.
  lap.away();
  await sleep(5000);
  const t2 = await make(two);
  await s.openBoard();
  await s.moveToDo(two);
  await sleep(8000);
  r = await told('a new task while lap is away', t2, two);
  check((await s.status(L, t2))?.status === 'open' && !/With Developer/.test(r.board), 'nobody is said to have it');
  await lap.back(); await s.rejoin('lap');
  check(!!(await s.holds(L, t2, D, 120000)), 'lap is back: D is given it');
  await sleep(4000);
  check(prompts(D, two) === 1, `once (${prompts(D, two)})`);
  await say('D works on it', t2, two, held);
} catch (e) { error = e; await s.shoot('error').catch(() => {}); console.log(`     at: ${flat(await page.locator('body').innerText().catch(() => '')).slice(0, 500)}`); }
await s.finish(error);
