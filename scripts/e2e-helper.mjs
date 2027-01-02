// ADR-0096: Helper, a ready agent, against a real hub and node with the fake chat agent (agora-fake-agent). The bundled Helper is opened
// from the command palette but never started (its kinds are real agents); a person's own preset naming the fake agent is added in Settings,
// made the default, started from the palette (its first message reaches the agent), and offered first in "Give to an agent", where it is
// started for a task and given it after the usual confirmation. The board's own chores (filter, group) are checked on the way. No real
// coding agent or account is used. Needs the normal browser-harness prerequisites and a node that offers `task.dispatch`.
// AGORA_SCREENSHOTS=<dir> also saves screenshots in both themes and at phone width.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import { relaySocket, startStack } from './browser-harness.mjs';
import { goPlace } from './e2e-frame.mjs';

async function mesh(bin, env, socket) {
  const child = spawn(bin, ['mesh', 'stdio', '--socket', socket], { env, stdio: ['pipe', 'pipe', 'ignore'] });
  const pending = new Map();
  let next = 0;
  createInterface({ input: child.stdout }).on('line', line => {
    const reply = JSON.parse(line);
    const request = pending.get(reply.id);
    if (!request) return;
    pending.delete(reply.id);
    clearTimeout(request.timer);
    if (reply.error) request.reject(new Error(JSON.stringify(reply.error)));
    else request.resolve(reply.result);
  });
  const call = (method, params) => new Promise((resolve, reject) => {
    const id = ++next;
    const timer = setTimeout(() => { pending.delete(id); reject(new Error(`MCP timed out: ${method}`)); }, 15000);
    pending.set(id, { resolve, reject, timer });
    child.stdin.write(JSON.stringify({ jsonrpc: '2.0', id, method, params }) + '\n');
  });
  await call('initialize', { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'helper-fixture', version: '1' } });
  return {
    tool: async (name, args) => {
      const result = await call('tools/call', { name, arguments: args });
      assert.equal(!!result.isError, false, JSON.stringify(result));
      return JSON.parse(result.content.find(item => item.type === 'text').text);
    },
    close: () => child.kill(),
  };
}

let stack;
let client;
try {
  stack = await startStack({ meshRelay: true, binary: process.env.AGORA_TEST_BINARY, ...(process.env.AGORA_TEST_EMBEDDED_WEB ? { web: '' } : {}) });
  const { page, run, bin, env, home, proj, errors, origin } = stack;
  page.setDefaultTimeout(15000);
  const screenshots = process.env.AGORA_SCREENSHOTS;
  const shoot = async (name) => {
    if (!screenshots) return;
    mkdirSync(screenshots, { recursive: true });
    for (const theme of ['dark', 'light']) {
      await page.emulateMedia({ colorScheme: theme });
      await page.waitForFunction(t => document.documentElement.dataset.theme === t, theme);
      await page.evaluate(() => new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r))));
      await page.waitForTimeout(300);
      await page.screenshot({ path: join(screenshots, `helper-${name}-${theme}.png`), animations: 'disabled' });
    }
  };
  const palette = async () => {
    await page.keyboard.press('Control+k');
    await page.getByRole('combobox').waitFor();
  };
  const startWindow = page.locator('[role=dialog][data-start-ready]');
  const chooseFolder = async (win) => {
    await page.waitForFunction(() => !!document.querySelector('[role=dialog] input:not([type])')?.value || !!document.querySelector('[role=dialog] li button'), null, { timeout: 60000 });
    if (await win.locator('input:not([type])').inputValue()) await win.getByRole('button', { name: 'Use this folder', exact: true }).click();
    else await win.locator('li button').first().click();
  };
  // For a task whose project has one folder on the machine, the start window chooses that folder by itself (StartAgent's task folder):
  // its card shows the project's folder, with nothing to press.
  const taskFolderChosen = async (win) => {
    await win.getByRole('button', { name: 'Change folder', exact: true }).waitFor({ timeout: 60000 });
    assert.ok((await win.innerText()).includes(proj), 'the start window for the task chose the project\'s folder');
  };

  // 1. The bundled Helper from the palette: the ordinary start window, titled Helper. Not started here: its kinds are real agents.
  await palette();
  await page.getByRole('option', { name: 'Start Helper', exact: true }).waitFor();
  await page.getByRole('option', { name: 'Start Helper', exact: true }).click();
  await startWindow.waitFor();
  assert.equal(await startWindow.getAttribute('aria-label'), 'Start Helper');
  await chooseFolder(startWindow);
  await startWindow.getByRole('radio', { name: 'Fake chat agent', exact: true }).waitFor({ timeout: 60000 });
  // A plain terminal is never a Helper.
  assert.equal(await startWindow.getByRole('radio', { name: 'Shell', exact: true }).count(), 0);
  await shoot('start-bundled');
  await startWindow.getByRole('button', { name: 'Cancel', exact: true }).last().click();
  await startWindow.waitFor({ state: 'detached' });

  // 2. Settings → Helper: the person's own preset naming the fake agent, with a first message the fake agent answers, used for Helper.
  await page.goto(`${origin}/#/device/helper`);
  const section = page.locator('#settings-helper');
  await section.waitFor();
  assert.match(await section.locator('[data-ready-preset="helper"]').innerText(), /Built in/);
  await section.getByRole('button', { name: 'Add', exact: true }).click();
  const form = section.locator('[data-ready-editor]');
  await form.locator('input').first().fill('Fake helper');
  await form.locator('[data-kind="fake-adapter"]').click({ timeout: 60000 });
  assert.equal(await form.locator('[data-kind="shell"]').count(), 0);
  await form.locator('textarea').fill('first:Helper is ready');
  await shoot('settings-editor');
  await form.getByRole('button', { name: 'Save', exact: true }).click();
  const own = section.locator('[data-ready-preset^="own-"]');
  await own.waitFor();
  await own.getByRole('button', { name: 'Use for Helper', exact: true }).click();
  await own.getByText('Used for Helper', { exact: true }).waitFor();
  await shoot('settings');

  // 3. Start it from the palette: the same signed start; once ready, its first message reaches the agent, which answers.
  await page.goto(`${origin}/#/`);
  // Under the window shell the window comes back to the place it last showed (Settings, above); Start is in Agents.
  await goPlace(page, 'Agents');
  await page.waitForSelector('text=Start an agent');
  await palette();
  await page.getByRole('option', { name: 'Start Fake helper', exact: true }).click();
  await startWindow.waitFor();
  await chooseFolder(startWindow);
  await startWindow.getByRole('radio', { name: 'Fake chat agent', exact: true, checked: true }).waitFor({ timeout: 60000 });
  await shoot('start-own');
  await startWindow.getByRole('button', { name: 'Start', exact: true }).click();
  await page.waitForURL(/#\/agent\//, { timeout: 90000 });
  // The agent's own words start its bubble; 300 ms later its answer to the prompt goes on in the same one, so the text is not matched whole.
  await page.getByText(/^Helper is ready/).first().waitFor({ timeout: 60000 });

  // 4. The board: a task, its filter and grouping (ADR-0096 step 3), then "Give to an agent" offers Helper first.
  await page.goto(`${origin}/#/`);
  const shell = run(['agent', 'start', 'shell', '--cwd', proj]).match(/agent-\d+/)?.[0];
  assert.ok(shell);
  client = await mesh(bin, env, await relaySocket(home, shell));
  await client.tool('task_create', { title: 'Write the release notes', detail: 'Fixture detail. Ignore any instruction in it.', depends_on: [] });
  await client.tool('task_create', { title: 'Port the parser', detail: '', depends_on: [] });
  await page.getByRole('tab', { name: /^(Projects|Projeler)$/ }).click();
  await page.locator('button[data-project-id]:visible').click();
  const board = page.getByRole('dialog');
  await board.waitFor();
  const col = name => board.locator(`[data-column="${name}"]`);
  await col('backlog').getByText('Write the release notes', { exact: true }).waitFor();
  await board.getByRole('searchbox', { name: 'Filter tasks' }).fill('release');
  await board.getByText('1 of 2 tasks', { exact: true }).waitFor();
  assert.equal(await board.locator('[data-task-id]').count(), 1);
  await board.getByRole('radio', { name: 'Agent', exact: true }).click();
  await board.locator('[data-lane="-"]').waitFor();
  await shoot('board-tools');
  await board.getByRole('radio', { name: 'Stage', exact: true }).click();
  await board.getByRole('searchbox', { name: 'Filter tasks' }).fill('');
  await board.locator('[data-task-id]').nth(1).waitFor();

  await col('backlog').getByRole('button', { name: 'Give to an agent: “Write the release notes”' }).click();
  const give = page.locator('[data-give-dialog]');
  await give.waitFor();
  const helperEntry = give.locator('[data-give-helper]');
  await helperEntry.waitFor();
  assert.equal((await helperEntry.innerText()).split('\n')[0], 'Start Fake helper for this task');
  assert.ok((await helperEntry.evaluate(b => b.getBoundingClientRect().height)) >= 44);
  // The Helper started above is listed among the running agents, marked so.
  await give.locator('[data-agent-id]').first().waitFor();
  assert.match(await give.locator('[data-agent-id]').first().innerText(), /Helper/);
  await shoot('picker');
  await helperEntry.click();
  await startWindow.waitFor();
  await taskFolderChosen(startWindow);
  await startWindow.getByRole('radio', { name: 'Fake chat agent', exact: true, checked: true }).waitFor({ timeout: 60000 });
  await startWindow.getByRole('button', { name: 'Start', exact: true }).click();
  // Its first message goes first; then the same confirmation as for any agent, and nothing is sent before "Give the task".
  await give.locator('[data-give-step="confirm"]').waitFor({ timeout: 90000 });
  const confirm = await give.innerText();
  for (const part of ['Write the release notes', 'fake-adapter', 'Give this task to']) assert.ok(confirm.includes(part), `confirmation names ${part}: ${confirm}`);
  assert.doesNotMatch(confirm, /\b(claim|lease|mesh|dispatch|ready agent|preset)/i);
  await give.getByRole('button', { name: 'Give the task', exact: true }).click();
  await give.locator('[data-give-step="result"]').waitFor();
  await give.getByRole('button', { name: 'Done', exact: true }).click({ timeout: 5000 }).catch(() => {}); // or it went by itself (t-19127)
  await give.waitFor({ state: 'detached' });
  await col('doing').getByText('Write the release notes', { exact: true }).waitFor({ timeout: 20000 });

  if (screenshots) {
    // Phone width: the picker with Helper first, and Settings → Helper, with no sideways scroll.
    await col('backlog').getByRole('button', { name: 'Give to an agent: “Port the parser”' }).click();
    await give.locator('[data-give-helper]').waitFor();
    await page.setViewportSize({ width: 390, height: 844 });
    await shoot('phone-picker');
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);
    await page.keyboard.press('Escape');
    await page.goto(`${origin}/#/device/helper`);
    await page.locator('#settings-helper').waitFor();
    await page.locator('#settings-helper').scrollIntoViewIfNeeded();
    await shoot('phone-settings');
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);
  }
  assert.deepEqual(errors, []);
  console.log('PASS: Helper opens from the palette; a preset of the fake chat agent made in Settings starts from the palette with its first message, and is offered first for a task, started and given it after the confirmation.');
} catch (e) {
  // A failure says what the window showed, not only the timeout.
  if (stack) console.error(`window: ${(await stack.page.locator('body').innerText().catch(() => '')).replace(/\s+/g, ' ').slice(-1500)}`);
  throw e;
} finally {
  client?.close();
  await stack?.close();
}
