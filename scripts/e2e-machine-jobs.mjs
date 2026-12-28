// t-12005 (ADR-0197 section 3, docs/ux/machine-jobs.md) in a real browser: a machine's Jobs. A node whose owner turned jobs on runs a shell
// agent (agora-fake-agent over its own mesh socket) that hands it four jobs: one that fails, one over its time limit, one that runs long, and
// one that must run alone.
//   1. The Machines place's row lists the running job ("Running · …") and the waiting one ("Waiting to run alone"), with the jobs' count;
//      the running one also says what it uses, where this machine gives a job a scope.
//   2. Ended is folded; opened, the failed job says "Failed (exit 3)", and its Output shows the program's own text; the one over its time says so.
//   3. A running job offers no Output yet (the node keeps a job's tail once it ended).
//   4. The agent's breakdown says its jobs, not counted in its figures, with a link to its machine.
//   5. The owner's Cancel asks once more, and the job then ends as Cancelled; the one that waited runs and finishes.
//   6. Both themes pass axe on the list, and the list is readable at 390 px (the phone frame's machine page).
// Only agora-fake-agent is used; see browser-harness.mjs for prerequisites. E2E_SHOTS=<dir> writes machine-jobs-e2e-*.png.
import { mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { checkA11y, startStack } from './browser-harness.mjs';
import { meshRelay } from './mesh-relay.mjs';
import { goPlace } from './e2e-frame.mjs';

let failed = false;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed = true; };
const shots = process.env.E2E_SHOTS;
if (shots) mkdirSync(shots, { recursive: true });
const shoot = async (page, name) => {
  if (!shots) return;
  for (const theme of ['dark', 'light']) {
    await page.emulateMedia({ colorScheme: theme });
    await page.waitForFunction((t) => document.documentElement.dataset.theme === t, theme);
    await page.screenshot({ path: join(shots, `machine-jobs-e2e-${name}-${theme}.png`) });
  }
  await page.emulateMedia({ colorScheme: null });
};

let stack;
let mesh;
try {
  // `jobs.uncapped`: this is about the window, not whether this machine's job scopes take a memory cap.
  stack = await startStack({ hostname: 'laptop-host', meshRelay: true, nodePolicy: 'jobs = on\njobs.uncapped = on\n' });
  const { page, run, proj, errors } = stack;
  page.setDefaultTimeout(15000);
  const shell = run(['agent', 'start', 'shell', '--cwd', proj]).match(/agent-\d+/)?.[0];
  check(!!shell, `a shell agent started (${shell})`);
  // A connection's tools are fixed when it starts, and the node turns jobs on once its check answers: connect until job_submit is listed.
  for (let i = 0; i < 40 && !mesh; i++) {
    const c = await meshRelay(stack.bin, stack.home, shell, 'machine-jobs');
    if ((await c.tools()).some((t) => t.name === 'job_submit')) mesh = c;
    else { c.close(); await new Promise((r) => setTimeout(r, 500)); }
  }
  check(!!mesh, 'the node offers the job tools');
  const submit = async (args) => {
    const r = await mesh.tool('job_submit', args);
    if (r.error || r.rpcError || !r.job_id) throw new Error(`job_submit: ${JSON.stringify(r)}`);
    return r.job_id;
  };
  const boom = await submit({ argv: ['sh', '-c', 'echo boom; exit 3'], class: 'test', note: 'fails on purpose', timeout_s: 60 });
  await mesh.tool('job_wait', { job_id: boom, timeout_s: 30 });
  const over = await submit({ argv: ['sleep', '60'], class: 'bench', note: 'takes too long', timeout_s: 2 });
  await mesh.tool('job_wait', { job_id: over, timeout_s: 30 });
  // Benchmarks, which take no memory cap (a test or build job is ended at once where this machine's job scopes cannot hold one), and
  // which run alone: the second waits for the first.
  // macOS caps nothing: a test job is watched there instead, and its figures come from that (t-15555); a benchmark is not watched.
  const watched = process.platform === 'darwin';
  const long = await submit({ argv: ['sh', '-c', 'echo started; while :; do i=0; while [ $i -lt 20000 ]; do i=$((i+1)); done; sleep 0.2; done'], class: watched ? 'test' : 'bench', note: 'runs long', timeout_s: 900 });
  await submit({ argv: ['sh', '-c', 'sleep 1'], class: 'bench', note: 'runs alone', timeout_s: 60 });

  // 1. The Machines place's row.
  await goPlace(page, 'Machines');
  await page.locator('[data-machine-health-row="laptop"] [data-machine-page]').first().click();
  const list = page.locator('[data-machine-jobs]').first();
  const running = list.locator('[data-job-state="running"]');
  check(await running.first().waitFor({ state: 'visible', timeout: 30_000 }).then(() => true, () => false), 'the machine lists its running job');
  const runText = await running.first().locator('.machine-jobs__state').innerText().catch(() => '');
  check(/^Running · /.test(runText), `it says how long it has run ("${runText}")`);
  // Its figures need a scope of its own (docs/backlog/follow-ups.md): a machine without a user manager measures none.
  const uses = await running.locator('.machine-jobs__state', { hasText: / [KMG]B/ }).first().innerText({ timeout: 40_000 }).catch(() => '');
  if (watched) check(/^Running · .* · [^·]+ CPU · [\d.]+ [KMG]B\b/.test(uses), `and what it uses now ("${uses}")`);
  else if (uses || process.env.E2E_JOB_FIGURES) check(/^Running · .* · [\d.]+ [KMG]B$/.test(uses), `and what it uses now ("${uses}")`);
  else console.log(`note a running job says no figures here (${long})`);
  const waitText = await list.locator('[data-job-state="waiting"] .machine-jobs__state').first().innerText().catch(() => '');
  check(/^Next · Waiting to run alone$/.test(waitText), `the exclusive job waits and says why ("${waitText}")`);
  check((await list.locator('.machine-jobs__head').innerText()).replace(/\s+/g, ' ').trim() === 'Jobs 1 running · 1 waiting', 'the head counts them');
  await shoot(page, 'list');

  // 2. Ended, folded, and the failed job's output.
  const fold = list.locator('[data-machine-jobs-ended]');
  check((await fold.getAttribute('aria-expanded')) === 'false', 'Ended is folded');
  await fold.click();
  const failedRow = list.locator('[data-job-state="done"]', { hasText: 'fails on purpose' }).first();
  const failText = await failedRow.locator('.machine-jobs__state').innerText().catch(() => '');
  check(/^Failed \(exit 3\)/.test(failText), `the failed job says its exit ("${failText}")`);
  const overText = await list.locator('[data-job-state="ended"]', { hasText: 'takes too long' }).locator('.machine-jobs__state').innerText().catch(() => '');
  check(/^Stopped at its time limit · /.test(overText), `the one over its time says so ("${overText}")`);
  await failedRow.locator('[data-job-output]').click();
  const panel = page.locator('[data-job-output-panel]');
  check(await panel.locator('pre', { hasText: 'boom' }).waitFor({ state: 'visible', timeout: 10_000 }).then(() => true, () => false), "its Output shows the program's own text");
  await shoot(page, 'output');
  await page.keyboard.press('Escape');

  // 3. No output for a running job yet.
  check(await running.first().locator('[data-job-output]').count() === 0, 'a running job offers no Output yet');
  await checkA11y(page, { include: '[data-machine-jobs]', label: "the machine's jobs", themes: ['dark', 'light'] });

  // 4. The agent's breakdown.
  await page.evaluate((id) => { window.location.hash = `#/agent/${encodeURIComponent(`laptop/${id}`)}`; }, shell);
  const fig = page.locator('[data-agent-use-figure]').first();
  if (await fig.waitFor({ state: 'visible', timeout: 60_000 }).then(() => true, () => false)) {
    await fig.click();
    const line = page.locator('[data-agent-use-breakdown] [data-agent-use-jobs]');
    const said = await line.innerText().catch(() => '');
    check(/1 running · 1 waiting, not counted above/.test(said), `the breakdown says its jobs ("${said.replace(/\s+/g, ' ')}")`);
    await line.locator('a').click();
    check(await page.locator('[data-machine-jobs]').first().waitFor({ state: 'visible', timeout: 10_000 }).then(() => true, () => false), 'its link opens the machine with its Jobs');
    check(await page.locator('[data-agent-use-breakdown]').count() === 0, 'and the breakdown closed');
  } else check(false, "the shell's pane says what it uses");

  // 5. The owner's Cancel, on the machine's page the breakdown's link opened.
  const row = page.locator('[data-machine-jobs]').first().locator('[data-job-state="running"]').first();
  await row.locator('[data-job-cancel]').click();
  check(await row.getByRole('alertdialog').isVisible(), 'Cancel asks once more');
  check(await page.evaluate(() => document.activeElement?.textContent) === 'Keep it', 'with the focus on Keep it');
  await shoot(page, 'confirm');
  await row.locator('[data-job-cancel-go]').click();
  const jobsNow = page.locator('[data-machine-jobs]').first();
  check(await jobsNow.locator('[data-job-state="running"], [data-job-state="waiting"]').first().waitFor({ state: 'detached', timeout: 30_000 }).then(() => true, () => false)
    || await jobsNow.locator('[data-job-state="running"], [data-job-state="waiting"]').count() === 0, 'the cancelled job and the one that waited leave the running and waiting');
  const ended = (await jobsNow.locator('[data-job-state] .machine-jobs__state').allInnerTexts()).map((s) => s.split(' · ')[0]);
  check(ended.includes('Cancelled') && ended.includes('Finished'), `the ended list has Cancelled and Finished (${ended.join(', ')})`);

  // 6. At 390 px, the phone frame's machine page.
  await page.setViewportSize({ width: 390, height: 844 });
  await page.evaluate(() => { window.location.hash = '#/machines'; });
  await page.locator('a[aria-label^="Manage"]').first().click();
  check(await page.locator('[data-machine-jobs] [data-job]').first().waitFor({ state: 'visible', timeout: 15_000 }).then(() => true, () => false), 'the phone\'s machine page lists the jobs');
  const overflow = await page.evaluate(() => { const el = document.querySelector('[data-machine-jobs]'); return el ? el.scrollWidth - el.clientWidth : -1; });
  check(overflow === 0, `nothing in the list runs past its width at 390 px (${overflow})`);
  await shoot(page, 'phone');
  check(errors.length === 0, `no page errors${errors.length ? `: ${errors[0]}` : ''}`);
} catch (e) {
  check(false, e.message);
  if (shots) await stack?.page.screenshot({ path: join(shots, 'machine-jobs-e2e-failed.png') }).catch(() => {});
} finally {
  mesh?.close();
  await stack?.close();
}
process.exit(failed ? 1 : 0);
