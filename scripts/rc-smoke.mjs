// Run through rc-smoke.sh. Only the executable under test supplies the browser assets.
import './own-git.mjs';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { startStack } from './browser-harness.mjs';
import { goPlace, pressAnswer } from './e2e-frame.mjs';
import { meshRelay } from './mesh-relay.mjs';
import { scratchHomeEnv } from './scratch-home.mjs';

assert(!process.env.AGORA_REMOTE_ORIGIN, 'Only local smoke tests are supported');
// The fake agents run their status line through `sh`, as Claude Code runs it through Bash. Without `sh` on PATH the Usage check
// only finds no plan reading, which looks like a product fault (t-10890).
try {
  execFileSync('sh', ['-c', 'exit 0'], { stdio: 'ignore' });
} catch {
  assert.fail('`sh` is not on PATH' + (process.platform === 'win32' ? ": put Git for Windows' usr\\bin first" : ''));
}
const shots = mkdtempSync(join(tmpdir(), 'rc-shots-'));
console.log('Screenshots', shots);
const scratch = mkdtempSync(join(tmpdir(), 'rc-'));
// On Windows the executables keep their .exe and are copied: a symlink there needs Developer Mode (t-10488).
const windows = process.platform === 'win32';
const exe = windows ? '.exe' : '';
const binary = join(scratch, 'agora' + exe);
const fake = join(scratch, 'agora-fake-agent' + exe);
const place = windows ? copyFileSync : symlinkSync;
const project = join(scratch, 'release');
const projectId = randomUUID();
let stack;
let page;
let chat;
let mesh;
let other;
let otherId;
let checks = 0;
let failed = 0;
const button = name => page.getByRole('button', { name, exact: true });
const goto = path => page.goto(stack.origin + '/#/' + path);
const desktop = { width: 1280, height: 800 };
const phone = { width: 390, height: 844 };

async function shot(name) {
  await page.screenshot({ path: join(shots, name + '.png'), animations: 'disabled', timeout: 5000 });
}
async function check(name, run, capture = true) {
  checks++;
  try {
    await run();
    if (capture) await shot(name);
    console.log('PASS', name);
  } catch (error) {
    failed++;
    console.error('FAIL', name, error.message.split('\n')[0]);
    if (page) await shot(name + '-failed').catch(() => {});
  }
}
function initProject(folder) {
  mkdirSync(folder);
  writeFileSync(join(folder, '.agent-project.json'), JSON.stringify({ project_id: projectId }) + '\n');
  for (const args of [['init', '-q', '-b', 'main'], ['add', '.'], ['commit', '-q', '-m', 'init']]) {
    execFileSync('git', ['-C', folder, ...args], { env: { ...process.env, GIT_AUTHOR_NAME: 'test', GIT_AUTHOR_EMAIL: 'test@example.invalid',
      GIT_COMMITTER_NAME: 'test', GIT_COMMITTER_EMAIL: 'test@example.invalid' } });
  }
}
function startAgent(run, kind, cwd) {
  const agent = run(['agent', 'start', kind, '--cwd', cwd]).match(/agent-\d+/)?.[0];
  assert(agent, 'missing agent id');
  return agent;
}

// Same real status-line input as crates/agora/tests/quota_demo.rs. Two fresh, equal,
// non-idle reports from fake agents are the evidence the window uses for a fold.
function quotaFixture(home) {
  const script = join(scratch, 'limits.toml');
  const input = JSON.stringify({ session_id: 'sample', cwd: project,
    rate_limits: { five_hour: { used_percentage: 43, resets_at: Math.floor(Date.now() / 1000) + 3600 } } });
  writeFileSync(script, '[[frame]]\ntext = "sample"\nstatusline = ' + JSON.stringify(input) + '\ninput = true\n');
  writeFileSync(join(home, 'manifests/sample.toml'), [
    // Windows runs a status line through Git Bash only for a manifest that names how to find it (engine 18).
    'kind = "sample"', 'display_name = "Sample limits"', 'version = "1"', 'min_engine = ' + (windows ? 18 : 10),
    '[process]', 'launch = ' + JSON.stringify([fake, '--script', script]),
    '[status_line]', ...(windows ? ['windows_bash_env = "CLAUDE_CODE_GIT_BASH_PATH"'] : []),
    'format = "claude_settings_json"', 'flag = ["--settings", "{settings_file}"]',
    'config_dir_env = "FAKE_CC_HOME"', 'user_settings = "settings.json"',
    '[[status_line.window]]', 'percent = "rate_limits.five_hour.used_percentage"', 'resets = "rate_limits.five_hour.resets_at"', 'minutes = 300',
    '[[rules]]', 'id = "never"', 'state = "working"', 'priority = 1', 'region = "bottom_lines(2)"', 'contains = "NEVER-ON-SCREEN"',
  ].join('\n') + '\n');
}

async function smoke() {
  // t-10891: HOME with its Windows twins, so nothing this script starts reads the person's own home.
  Object.assign(process.env, scratchHomeEnv(scratch));
  place(resolve(process.argv[2]), binary);
  place(resolve(process.argv[3]), fake);
  initProject(project);
  stack = await startStack({ binary, web: null, localAlias: true, viewport: desktop, hostname: 'desk', meshRelay: true,
    projects: [project], nodePolicy: 'board.local_review = id:' + projectId + '\n' });
  const { run, home, proj, bin, origin } = stack;
  // The harness launches both roles directly. Give status the same machine record a local setup writes.
  writeFileSync(join(home, 'machine.toml'), [
    'roles = ["hub", "node"]', 'ui = "web"', 'hub_listen = "127.0.0.1:' + stack.port + '"',
    'hub_dir = ' + JSON.stringify(stack.hubDir), 'node_projects = ' + JSON.stringify([proj, project]),
  ].join('\n') + '\n', { mode: 0o600 });
  page = stack.page;
  page.setDefaultTimeout(15000);
  await check('01-home', async () => {
    await goto('');
    await goPlace(page, 'Home');
    await page.locator('nav.shell-bar').getByRole('button', { name: /^Home\b/ }).waitFor();
  });
  await check('02-start', async () => {
    await stack.start('Fake chat agent');
    await page.locator('form textarea').waitFor();
  });
  await check('03-approval', async () => {
    writeFileSync(join(home, 'manifests/approve.toml'),
      'kind = "approve"\ndisplay_name = "Example"\nversion = "1"\nmin_engine = 1\n[adapter]\ncommand = ' +
      JSON.stringify([fake, '--adapter', '--scopes']) + '\n');
    chat = startAgent(run, 'approve', proj);
    await goto('agent/' + encodeURIComponent('laptop/' + chat));
    for (const [action, answer] of [['run_command', 'Allow'], ['write_file', 'Deny']]) {
      await page.locator('form textarea').fill('ask:' + action + ' release-sample|example');
      await button('Send').click();
      const choice = page.locator('[data-pinned-approvals]').getByRole('button', { name: answer, exact: true }).first();
      await choice.click();
      await choice.waitFor({ state: 'hidden' });
    }
    await goto('audit');
    for (const name of ['Allowed once', 'Denied']) await page.getByText(name, { exact: true }).first().waitFor();
  });
  await check('04-board', async () => {
    otherId = startAgent(run, 'shell', proj);
    other = await meshRelay(bin, home, otherId, 'rc-smoke-other');
    const shell = startAgent(run, 'shell', project);
    mesh = await meshRelay(bin, home, shell, 'rc-smoke');
    const { task_id } = await mesh.tool('task_create', { title: 'Review release notes' });
    assert(task_id);
    const task = async () => (await mesh.tool('task_list', { task_id }))[0];
    await mesh.tool('task_claim', { task_id });
    assert.equal((await task()).status, 'claimed');
    await mesh.tool('task_complete', { task_id, summary: 'Notes checked' });
    assert.equal((await task()).status, 'review');
    await goto('');
    await page.setViewportSize(phone);
    await page.locator('[data-phone-tab="projects"]').click();
    await page.locator('[data-phone-board-project]').selectOption({ label: 'release · desk' });
    await page.locator('[data-lane-tab="review"]').click();
    const card = page.locator('li[data-task-id]').filter({ hasText: 'Review release notes' });
    await card.waitFor();
    await shot('04-review');
    await card.getByRole('button', { name: 'Read report', exact: true }).click();
    await pressAnswer(card.getByRole('button', { name: 'Accept', exact: true }));
    for (let i = 0; i < 50; i++) {
      if ((await task()).status === 'done') {
        await page.locator('[data-lane-tab="done"]').click();
        await card.waitFor();
        return;
      }
      await sleep(200);
    }
    assert.fail('task did not reach Done');
  });
  await check('05-team', async () => {
    await page.locator('[data-phone-board] [data-project-view="team"]').click();
    await page.locator('[data-phone-team] [data-project-team]').waitFor();
  });
  await check('06-phone-home', async () => {
    await page.setViewportSize(phone);
    await goto('');
    await page.locator('[data-phone-tab="home"][aria-current="page"]').waitFor();
    assert(await page.evaluate(() => innerWidth === 390 && document.documentElement.scrollWidth <= innerWidth));
  });
  await page.setViewportSize(desktop);
  await check('07-usage', async () => {
    quotaFixture(home);
    const second = join(scratch, 'other');
    mkdirSync(second);
    const peer = await stack.addNode({ id: 'peer', hostname: 'studio', project: second });
    startAgent(run, 'sample', proj);
    startAgent(peer.run, 'sample', second);
    await goto('');
    await goPlace(page, 'Usage');
    const folded = page.locator('[data-quota-folded="readings"]').first();
    await folded.locator('summary').click();
    const names = await folded.locator('details li strong').allTextContents();
    assert.deepEqual(names.sort(), ['desk', 'studio']);
    assert.match(await folded.innerText(), /43/);
  });
  await check('08-devices-qr', async () => {
    await goto('device/devices');
    const qr = page.getByRole('img', { name: 'QR code of ' + origin, exact: true });
    await qr.scrollIntoViewIfNeeded();
    await qr.waitFor();
  });
  await check('09-markdown', async () => {
    assert(chat);
    await goto('agent/' + encodeURIComponent('laptop/' + chat));
    await button('History').click();
    const [download] = await Promise.all([page.waitForEvent('download'), button('Download as Markdown').click()]);
    assert.equal(download.suggestedFilename(), 'conversation.md');
    assert.match(readFileSync(await download.path(), 'utf8'), /release-sample/);
    await page.keyboard.press('Escape');
  });
  await check('10-language', async () => {
    await goto('device');
    for (const language of ['tr', 'en']) {
      await page.getByRole('combobox', { name: /^(Language|Dil)$/ }).selectOption(language);
      await page.waitForFunction(lang => document.documentElement.lang === lang, language);
      await page.getByRole('combobox', { name: language === 'tr' ? 'Dil' : 'Language', exact: true }).waitFor();
      if (language === 'tr') await shot('10-turkish');
    }
  });
  await check('11-theme', async () => {
    for (const colorScheme of ['dark', 'light']) {
      await page.getByRole('radio', { name: colorScheme === 'dark' ? 'Dark' : 'Light', exact: true }).click();
      await page.waitForFunction(mode => document.documentElement.dataset.theme === mode, colorScheme);
      if (colorScheme === 'dark') await shot('11-dark');
    }
  });
  await check('12-palette', async () => {
    await goto('');
    await page.keyboard.press('Control+k');
    await page.getByRole('option', { name: 'Go to Home', exact: true }).waitFor();
  });
  await check('cli-broadcast', async () => {
    const command = ['hub', 'broadcast', '--hub-dir', stack.hubDir, '--machine', 'laptop', '--kind', 'shell'];
    const body = 'Release notes · ğ';
    const out = run([...command, '--project', 'id:' + projectId, body]);
    // cli-everyone-counts in the harness's English locale.
    assert.match(out, /one agent.*0 machines/);
    assert(!out.includes(body), 'unexpected message in CLI output');

    // The hub counts recipients before the node processes its queued copies.
    let copies = [];
    for (let i = 0; i < 50; i++) {
      const inbox = await mesh.tool('inbox');
      assert(Array.isArray(inbox));
      copies = inbox.filter(m => m.body === '[#all] ' + body);
      if (copies.length) break;
      await sleep(100);
    }
    assert.equal(copies.length, 1, 'selected project delivery count');
    assert.equal(copies[0].provenance.kind, 'person');

    // Confirm the other inbox works without spending a second broadcast in the same minute.
    const { message_id } = await mesh.tool('send_message', { to: otherId, body: 'Inbox check' });
    assert(message_id);
    await sleep(500); // Allow any late copy on the same node to reach the other inbox.
    const inbox = await other.tool('inbox');
    assert(Array.isArray(inbox) && inbox.some(m => m.message_id === message_id));
    assert(!inbox.some(m => m.body === '[#all] ' + body), 'unexpected delivery to the other project');
  }, false);
  for (const args of [['status'], ['doctor'], ['agent', 'list'], ['agent', '--help']]) {
    await check('cli-' + args.join('-').replace('---', '-'), () => {
      const out = run(args);
      assert(out.trim(), 'empty output');
      if (args[0] === 'status') assert.equal(out.match(/is running/g)?.length, 2, 'expected both hub and node running');
      if (args[1] === 'list') assert.match(out, /agent-\d+/);
    }, false);
  }
  assert.equal(stack.errors.length, 0, 'browser errors');
}

try {
  await smoke();
} catch (error) {
  failed++;
  // The sign-in diagnostic from the harness can contain the temporary login code.
  console.error('FAIL', stack ? 'browser' : 'setup', error.message.split('\n')[0].split(';')[0]);
} finally {
  other?.close();
  mesh?.close();
  await stack?.close();
  rmSync(scratch, { recursive: true, force: true });
}
console.log(checks, 'checks,', failed, 'failures');
if (failed || checks !== 17) process.exitCode = 1;
