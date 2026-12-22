// End-to-end check of a plugin installed on the hub (ADR-0114 decision 6, build step 3) with a real hub, node and window: the owner
// installs the sample plugin on the hub's machine (`agora hub plugin add`); the window lists it as the hub's (not "development"), offers
// none of its panes until the person shows it, keeps the person's grant on the hub (not in the browser) so a reload draws it at once with
// the real agents, and drops it at the next load once the owner removed it (`agora hub plugin remove`).
// A terminal-link grant opens the installed plugin's panel until the owner replaces its reviewed declaration.
//
// Then the community catalog (ADR-0114 decision 7, build step 4): an index signed with `ssh-keygen -Y sign` (a key made for the run) is
// served on this machine; the owner pins the key, turns the catalog on and fetches it; the window lists the plugin as available, read
// only, with the owner's command; once the owner installs it from the catalog (`--yes`) the window lists it as the hub's and the catalog
// has nothing more. SHOT_DIR, when set, gets the plugins dialog with the catalog in both themes.
//
//   cargo build -p agora -p agora-fake-agent && (cd apps/web && npm ci && npm run gen && npm run build)
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/e2e-plugin-hub.mjs
//
// AGORA_BIN names another agora binary (default target/debug/agora); AGORA_TEST_PORT a fixed port for the hub (default: a free one).
import { execFileSync, spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { startStack } from './browser-harness.mjs';
import { watchNetwork } from './e2e-network.mjs';
import { pack } from './pack-plugin.mjs';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('..', import.meta.url));
let failed = 0;
let total = 0;
const check = (ok, what) => { total++; console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed++; };

const layout = JSON.stringify({ version: 1, layout: { version: 1, root: { type: 'pane', id: 'p1', panel: 'plugin.sample-agents.list' } }, focus: 'p1', touched: true });
let stack;
let net;
try {
  // The network process is watched from the sign-in page on.
  const atSignIn = (page) => { net = watchNetwork(page.context().browser()); return net.mark(); };
  stack = await startStack({ atSignIn, ...(process.env.AGORA_BIN ? { binary: process.env.AGORA_BIN } : {}) });
  const { page, run, hubDir, work, proj, errors } = stack;
  page.setDefaultTimeout(15000);
  // A load cut short by a dead network process is done again on the same page, whose storage the run builds on; the page errors of the
  // load that was cut go with it. Everything between two loads changes the hub, so it runs once: a failure there only says the process died.
  const load = () => {
    const before = errors.length;
    return net.step('a load of the window', async () => {
      await page.reload();
      await page.waitForSelector('[data-layout-root]');
    }, { again: () => { errors.length = before; } });
  };
  // The window's console errors and warnings, for a failure's message (a frame's CSP notice about `webrtc` is left out: every frame says it).
  const consoleLines = [];
  page.on('console', (m) => { if ((m.type() === 'error' || m.type() === 'warning') && !m.text().includes("directive 'webrtc'")) consoleLines.push(`${m.type()}: ${m.text().slice(0, 200)}`); });
  run(['agent', 'start', 'shell', '--cwd', proj]);
  const file = join(work, 'sample-agents.json');
  writeFileSync(file, pack(join(root, 'apps/web/plugins/sample')));
  const added = run(['hub', 'plugin', 'add', file, '--hub-dir', hubDir]);
  check(/Installed Agent list 0\.1\.0 \(sample-agents\)/.test(added), `the owner installs it on the hub's machine (${added.trim()})`);

  const plugins = async () => {
    await page.waitForSelector('[data-layout-root]');
    await page.keyboard.press('Control+KeyK');
    const search = page.locator('.palette__input');
    await search.fill('Plugins');
    await search.press('Enter');
    await page.waitForSelector('[data-plugins-dialog]');
  };
  const done = () => page.getByRole('button', { name: 'Done' }).click();
  const frames = () => page.locator('iframe[data-plugin-frame="sample-agents"]').count();

  // The window was open before the plugin was installed: it is offered at the next load.
  // The window, not yet arranged by the person, opens the agent started above by itself and saves its layout 200 ms later (Console.tsx).
  // A save landing after the seed below put the window back to Fleet and that agent, with no pane for the plugin (CI run 47354971803;
  // forced on the Mac, 3 of 3). So the layout is seeded once the window has saved the agent it opened.
  await page.waitForFunction(() => /"panel":"agent"/.test(localStorage.getItem('agora.workspace.v1') ?? ''), null, { timeout: 15000 });
  const terminalLayout = await page.evaluate(() => localStorage.getItem('agora.workspace.v1'));
  // Written once as the reloaded page starts, before the window reads it (as e2e-pane-composer, 191fa2455): the page open now may save
  // its own layout after a write made from here on a slow runner. Top frame only; later loads keep what the page saved.
  await page.addInitScript((value) => {
    try {
      if (window !== window.top || sessionStorage.getItem('e2e.layout-seeded')) return;
      localStorage.setItem('agora.workspace.v1', value);
      sessionStorage.setItem('e2e.layout-seeded', '1');
    } catch { /* an opaque frame has no storage */ }
  }, layout);
  await load();
  await plugins();
  const row = page.locator('[data-plugin-row="sample-agents"]');
  await row.waitFor().catch(async (e) => { throw new Error(`${e.message.split('\n')[0]}; the dialog: ${(await page.locator('[data-plugins-dialog]').innerText()).replace(/\s+/g, ' ')}`); });
  const text = await row.innerText();
  check(text.includes('installed in your Agora') && !text.includes('development') && !(await row.getByRole('button', { name: 'Remove' }).count()),
    `the window lists it as the hub's, without Remove (${text.replace(/\s+/g, ' ')})`);
  await done();
  check((await frames()) === 0, 'none of its panes is drawn before the person shows it');

  await plugins();
  await row.getByRole('button', { name: 'Look at it' }).click();
  await page.locator('input[data-cap="agents.read"]').check();
  await page.locator('[data-plugin-save]').click();
  await row.getByText('It sees one thing you allowed').waitFor();
  const granted = (await row.innerText()).replace(/\s+/g, ' ');
  await done();
  // The frame itself first (CI run 47248835085: the dialog said it was allowed, and in 30 s no frame came): when it does not come, the
  // failure says what the pane shows instead (the unknown-panel placeholder, a stopped frame), what the dialog said, the layout and the
  // window's errors, so the next one can be told apart.
  const shown = page.locator('iframe[data-plugin-frame="sample-agents"]');
  await shown.waitFor({ timeout: 15000 }).catch(async (e) => {
    const pane = (await page.locator('[data-layout-root]').innerText().catch(() => '?')).replace(/\s+/g, ' ').slice(0, 400);
    const stopped = await page.locator('[data-plugin-stopped]').count();
    const kept = await page.evaluate(() => localStorage.getItem('agora.workspace.v1'));
    throw new Error(`${e.message.split('\n')[0]}; the pane: ${pane}; stopped frames: ${stopped}; the dialog said: ${granted}; the layout: ${kept}; `
      + `console: ${consoleLines.slice(-10).join(' | ') || 'nothing'}; page errors: ${errors.join('; ') || 'none'}`);
  });
  const frame = page.frameLocator('iframe[data-plugin-frame="sample-agents"]');
  await frame.locator('li').first().waitFor({ timeout: 15000 }).catch(() => {});
  const rows = await frame.locator('li').count();
  const dev = await shown.getAttribute('data-plugin-dev');
  check(rows > 0 && dev === null, `once shown, its pane draws the real agents (${rows}), not marked development`);

  // The grant is the hub's, not this browser's: a reload draws it at once, and nothing about it is in this browser's storage.
  await load();
  await page.frameLocator('iframe[data-plugin-frame="sample-agents"]').locator('li').first().waitFor({ timeout: 15000 }).catch(() => {});
  const local = await page.evaluate(() => localStorage.getItem('agora.plugins.grants.v1'));
  check((await frames()) === 1 && !(local ?? '').includes('sample-agents'), `after a reload it is drawn with the grant the hub kept (browser grants: ${local})`);

  const removed = run(['hub', 'plugin', 'remove', 'sample-agents', '--hub-dir', hubDir]);
  check(removed.includes('Removed sample-agents'), `the owner removes it (${removed.trim()})`);
  await load();
  await page.waitForTimeout(2000);
  const placeholder = await page.locator('[data-layout-root]').innerText();
  await plugins();
  check((await frames()) === 0 && (await row.count()) === 0 && placeholder.includes('This plugin is not added') && !placeholder.includes('plugin.sample-agents.list'),
    'at the next load it is gone from the window, its pane a placeholder');
  await done();

  const ticketFile = join(work, 'terminal-ticket.json');
  const ticketBundle = JSON.parse(pack(join(root, 'apps/web/plugins/terminal-link')));
  const installTicket = () => {
    writeFileSync(ticketFile, JSON.stringify(ticketBundle));
    run(['hub', 'plugin', 'add', ticketFile, '--hub-dir', hubDir]);
  };
  installTicket();
  await page.addInitScript((value) => {
    if (window !== window.top || sessionStorage.getItem('e2e.ticket-layout')) return;
    localStorage.setItem('agora.workspace.v1', value);
    sessionStorage.setItem('e2e.ticket-layout', '1');
  }, terminalLayout);
  await load();
  const ticketRow = page.locator('[data-plugin-row="terminal-ticket"]');
  const ticketLink = page.locator('input[data-cap="links.handle"]');
  await plugins();
  await ticketRow.getByRole('button', { name: 'Look at it' }).click();
  check(!(await ticketLink.isChecked()), 'a new hub plugin starts with terminal links off');
  await ticketLink.check();
  await page.locator('[data-plugin-save]').click();
  await ticketRow.getByText('It sees nothing of yours.').waitFor();
  await done();
  await page.locator('.xterm:visible .xterm-helper-textarea').first().focus();
  const ticketText = 'ENG-123';
  const ticketCell = async () => {
    await page.keyboard.type("printf '%s\\n' 'ENG-'123");
    await page.keyboard.press('Enter');
    const screen = page.locator('.xterm-screen:visible').first();
    await screen.locator('.xterm-rows > div').filter({ hasText: /^\s*ENG-123\s*$/ }).last().waitFor();
    return screen.evaluate((el, text) => {
      const box = el.getBoundingClientRect();
      const host = el.closest('[data-cols][data-rows]');
      const rows = [...el.querySelectorAll('.xterm-rows > div')];
      const row = rows.findLastIndex((line) => line.textContent.trim() === text);
      if (row < 0) throw new Error('terminal output row not found');
      return [box.x + box.width / Number(host.dataset.cols) / 2, box.y + (row + 0.5) * box.height / Number(host.dataset.rows)];
    }, ticketText);
  };
  const firstCell = await ticketCell();
  await page.mouse.move(...firstCell);
  await page.locator('.terminal-link', { hasText: 'Open in Terminal ticket: Ticket number' }).waitFor();
  await page.mouse.click(...firstCell);
  const ticketFrame = page.frameLocator('iframe[data-plugin-frame="terminal-ticket"]');
  await ticketFrame.getByText(ticketText, { exact: true }).waitFor();
  check(await page.locator('iframe[data-plugin-frame="terminal-ticket"]').getAttribute('inert') !== null, 'the reviewed hub link opens its panel and delivers the ticket to an inert frame');

  const manifestName = 'agora-plugin.json';
  const ticketManifest = JSON.parse(Buffer.from(ticketBundle.files[manifestName], 'base64').toString('utf8'));
  ticketManifest.links[0].label = 'Changed ticket number';
  ticketBundle.files[manifestName] = Buffer.from(JSON.stringify(ticketManifest)).toString('base64');
  installTicket();
  await load();
  await plugins();
  await ticketRow.locator('[data-plugin-link-review]').waitFor();
  if (process.env.SHOT_DIR) {
    mkdirSync(process.env.SHOT_DIR, { recursive: true });
    for (const scheme of ['dark', 'light']) {
      await page.emulateMedia({ colorScheme: scheme });
      await page.locator('[data-plugins-dialog]').screenshot({ path: join(process.env.SHOT_DIR, `hub-link-review-${scheme}.png`) });
    }
    await page.emulateMedia({ colorScheme: 'dark' });
  }
  await ticketRow.getByRole('button', { name: 'Look again' }).click();
  check(await page.locator('[data-plugins-dialog]').getByText('Changed ticket number').isVisible() && !(await ticketLink.isChecked()),
    'a replacement at the same version asks for review of the new declaration with links off');
  await ticketLink.check();
  await page.locator('[data-plugin-save]').click();
  await ticketRow.locator('[data-plugin-link-review]').waitFor({ state: 'hidden' });
  await done();
  await page.locator('.xterm:visible .xterm-helper-textarea').first().focus();
  const secondCell = await ticketCell();
  await page.mouse.move(...secondCell);
  await page.locator('.terminal-link', { hasText: 'Open in Terminal ticket: Changed ticket number' }).waitFor();
  check(true, 'the replacement offers its link after review');
  run(['hub', 'plugin', 'remove', 'terminal-ticket', '--hub-dir', hubDir]);

  // The community catalog, signed as the maintainer signs it.
  const key = join(work, 'catalog');
  execFileSync('ssh-keygen', ['-q', '-t', 'ed25519', '-N', '', '-C', 'catalog', '-f', key]);
  const archive = Buffer.from(pack(join(root, 'apps/web/plugins/sample')));
  const m = JSON.parse(readFileSync(join(root, 'apps/web/plugins/sample/agora-plugin.json'), 'utf8'));
  const index = JSON.stringify({ 'agora-plugin-catalog': 1, serial: 1, plugins: [{ id: m.id, name: m.name, version: m.version, author: m.author,
    licence: m.licence, description: 'Lists the agents and their states in the theme\'s colours.', capabilities: m.capabilities,
    sha256: createHash('sha256').update(archive).digest('hex'), size: archive.length, file: `plugins/${m.id}/${m.id}-${m.version}.json` }] });
  writeFileSync(join(work, 'index.json'), index);
  execFileSync('ssh-keygen', ['-Y', 'sign', '-f', key, '-n', 'agora-plugin-catalog', join(work, 'index.json')], { stdio: 'ignore' });
  const cat = join(work, 'cat');
  mkdirSync(join(cat, 'plugins', m.id), { recursive: true });
  writeFileSync(join(cat, 'index.json'), index);
  writeFileSync(join(cat, 'index.json.sig'), readFileSync(join(work, 'index.json.sig')));
  writeFileSync(join(cat, 'plugins', m.id, `${m.id}-${m.version}.json`), archive);
  // In a process of its own: the commands below run synchronously, so a server in this process could not answer them.
  const server = spawn(process.execPath, ['-e', `const fs = require('node:fs'), path = require('node:path');
    const s = require('node:http').createServer((q, r) => { const f = path.join(${JSON.stringify(cat)}, path.normalize(q.url));
      fs.readFile(f, (e, b) => { r.writeHead(e ? 404 : 200); r.end(e ? '' : b); }); });
    s.listen(0, '127.0.0.1', () => console.log(s.address().port));`], { stdio: ['ignore', 'pipe', 'inherit'] });
  const port = await new Promise((r) => server.stdout.once('data', (d) => r(String(d).trim())));
  const url = `http://127.0.0.1:${port}/index.json`;
  try {
    const keyed = run(['hub', 'plugins', 'key', 'set', `${key}.pub`, '--hub-dir', hubDir]);
    run(['hub', 'plugins', 'on', '--hub-dir', hubDir]);
    const updated = run(['hub', 'plugins', 'update', '--url', url, '--hub-dir', hubDir]);
    check(keyed.includes('SHA256:') && /1 plugins kept, 0 refused/.test(updated), `the owner pins the key and fetches the signed index (${updated.trim().split('\n')[0]})`);
    await load();
    await plugins();
    const offered = page.locator(`[data-catalog-row="${m.id}"]`);
    await offered.waitFor();
    const command = await offered.locator('[data-catalog-command]').innerText();
    check(command === `agora hub plugins install ${m.id}` && (await offered.getByRole('button').count()) === 0
      && (await offered.innerText()).includes('The colours of your theme'),
    `the window lists it from the catalog, read only, with the owner's command (${command})`);
    if (process.env.SHOT_DIR) {
      for (const scheme of ['dark', 'light']) {
        await page.emulateMedia({ colorScheme: scheme });
        await page.waitForTimeout(300);
        await page.locator('[data-plugins-dialog]').screenshot({ path: join(process.env.SHOT_DIR, `plugin-catalog-${scheme}.png`) });
      }
      await page.emulateMedia({ colorScheme: 'dark' });
    }
    await done();
    const installed = run(['hub', 'plugins', 'install', m.id, '--yes', '--hub-dir', hubDir]);
    check(installed.includes(`Installed ${m.name} ${m.version} (${m.id}) from the catalog`), `the owner installs it from the catalog (${installed.trim().split('\n').pop()})`);
    await load();
    await plugins();
    await row.waitFor();
    check((await offered.count()) === 0 && (await page.locator('[data-plugin-catalog]').innerText()).includes('installed already'),
      'then the window lists it as the hub\'s, and the catalog has nothing more to install');
    await done();
  } finally {
    server.kill();
  }
  check(errors.length === 0, `no page errors (${errors.join('; ')})`);
} catch (e) {
  check(false, `the run went through: ${e.message.split('\n')[0]}`);
} finally {
  const died = failed ? await net?.said() : '';
  if (died) console.log(`note: ${died}; the failure above may be its doing, not the window's`);
  await stack?.close();
}
console.log(`\n${total - failed}/${total} passed`);
process.exit(failed ? 1 : 0);
