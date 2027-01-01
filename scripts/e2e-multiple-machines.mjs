// Same portable project on separately enrolled nodes with identical host names. Only fake adapters are started.
// AGORA_TEST_BINARY + AGORA_TEST_EMBEDDED_WEB can exercise a previously installed client as a regression baseline.
import './own-git.mjs';
import { copyFileSync, existsSync, mkdirSync, realpathSync, writeFileSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
import { join } from 'node:path';
import { openStart, startStack } from './browser-harness.mjs';
let stack;
const check = (ok, message) => { if (!ok) throw new Error(message); console.log(`PASS: ${message}`); };
try {
  stack = await startStack({ hostname: 'shared-host', binary: process.env.AGORA_TEST_BINARY,
    ...(process.env.AGORA_TEST_EMBEDDED_WEB ? { web: null } : {}) });
  const { page, run, addNode, proj, work, env, origin, errors } = stack;
  page.setDefaultTimeout(12000);
  run(['project', 'init', '--cwd', proj]);
  const copy = join(work, 'other copy');
  execFileSync('git', ['clone', '--quiet', proj, copy], { env });
  copyFileSync(join(proj, '.agent-project.json'), join(copy, '.agent-project.json'));
  writeFileSync(join(proj, 'local-only.txt'), 'local change stays on the first node');
  const desktop = await addNode({ id: 'desktop', project: copy, hostname: 'shared-host' });
  const launch = async (node, folder) => {
    await page.goto(`${origin}/#/`);
    await openStart(page);
    // Two names this long do not fit side by side, so the machines are a list.
    await page.getByRole('combobox', { name: 'Machine', exact: true }).click();
    await page.locator(`[role=option][data-value="${node}"]`).click();
    await page.getByLabel('Working folder', { exact: true }).fill(folder);
    await page.getByRole('button', { name: 'Use this folder', exact: true }).click();
    await page.getByRole('button', { name: 'Start', exact: true }).waitFor();
    await page.getByRole('radio', { name: 'Fake chat agent', exact: true }).click();
    await page.getByRole('button', { name: 'Start', exact: true }).click();
    await page.locator('[role=dialog]').waitFor({ state: 'detached' });
    await page.waitForURL(/#\/agent\//);
    const id = decodeURIComponent(new URL(page.url()).hash.slice('#/agent/'.length));
    await page.locator('form textarea').fill('cwd');
    await page.getByRole('button', { name: 'Send', exact: true }).click();
    // The fake agent answers with JSON, where a Windows path's backslashes are escaped.
    await page.waitForFunction(path => document.querySelector('[aria-label="Conversation"]')?.textContent.includes(path), JSON.stringify(realpathSync(folder)).slice(1, -1));
    return id;
  };
  // Home opens the Fleet panel in front of the agents' tabs (ADR-0129): close it, so the agent's pane and its address are in view
  // (as e2e-layout does). Its label follows the window's language.
  const closeFleet = async () => {
    const tab = page.locator('main [role=tab]').filter({ hasText: /^\s*(Fleet|Genel durum)\s*$/ });
    await tab.first().waitFor({ timeout: 3000 }).catch(() => {});
    if (await tab.count()) await tab.first().locator('button').click();
  };
  // Then bring the agent's tab to the front: home keeps the order the agents were last opened in, not the order they started in.
  // The agent's address is in its pane's ⋯ (t-4239): open that menu, in the window's language.
  const paneMenu = async (id, menuName = /^Pane options: /) => {
    await closeFleet();
    const body = page.locator(`[data-agent="${id}"]`);
    for (const tab of await page.locator('main [role=tab]').all()) {
      if (await body.count()) break;
      await tab.click();
    }
    await body.waitFor();
    const pane = await body.getAttribute('data-pane');
    await page.locator('[data-bar-frame]').filter({ has: page.locator(`#tab-${pane}`) }).getByRole('button', { name: menuName }).click();
    return page.getByRole('menu');
  };
  const first = await launch('laptop', proj);
  const second = await launch('desktop', copy);
  await page.goto(`${origin}/#/`);
  // The old frame's project select, or the window shell's project picker (t-3977): one project, counted on both machines.
  const projectFilter = page.locator('aside select');
  const picker = page.locator('aside .agent-list-head__project');
  await projectFilter.or(picker).first().waitFor();
  const shellPicker = !(await projectFilter.count());
  if (shellPicker) {
    await picker.click();
    const rows = page.getByRole('menu').getByRole('menuitemradio');
    await rows.nth(1).waitFor();
    const projectRows = await rows.allTextContents();
    check(projectRows.length === 2 && /2\s*$/.test(projectRows[1]), 'one logical project counts the agents of two node identities even with identical host names');
    await page.keyboard.press('Escape');
  } else {
    await projectFilter.locator('option').nth(1).waitFor({ state: 'attached' });
    const projectOptions = await projectFilter.locator('option').allTextContents();
    check(projectOptions.length === 2 && projectOptions[1].includes('2 machines'), 'one logical project counts two node identities even with identical host names');
  }
  const machineSections = await page.locator('aside section[data-machine-id]').evaluateAll(sections => sections.map(section => section.dataset.machineId));
  check(machineSections.length === 2 && machineSections.includes('laptop') && machineSections.includes('desktop'),
    'same-named machines remain separate in navigation');
  check(first === 'laptop/agent-1' && second === 'desktop/agent-1', 'sessions keep their own node-qualified addresses');
  check(!existsSync(join(copy, 'local-only.txt')), 'portable identity never synchronizes local edits');
  if (shellPicker) { await picker.click(); await page.getByRole('menu').getByRole('menuitemradio').nth(1).click(); }
  else await projectFilter.selectOption(await projectFilter.locator('option').nth(1).getAttribute('value'));
  // WebKit (E2E_ENGINE=webkit) knows no clipboard permissions: there the page may use the clipboard without them.
  await page.context().grantPermissions(['clipboard-read', 'clipboard-write']).catch(() => {});
  await (await paneMenu(first)).getByRole('menuitem', { name: 'Copy agent address', exact: true }).click();
  // WebKit lets a page write the clipboard on a click but not read it back from a script: there the read is skipped.
  const pasted = await page.evaluate(() => navigator.clipboard.readText()).catch(() => undefined);
  check(pasted === first || (pasted === undefined && process.env.E2E_ENGINE === 'webkit'), 'clipboard receives the actual agent routing address');
  const shots = process.env.AGORA_SCREENSHOTS;
  const capture = async (prefix) => {
    if (!shots) return;
    mkdirSync(shots, { recursive: true });
    for (const theme of ['dark', 'light']) {
      await page.evaluate(t => { document.documentElement.dataset.theme = t; }, theme);
      await page.screenshot({ path: join(shots, `${prefix}-${theme}.png`), fullPage: true, animations: 'disabled' });
    }
  };
  await capture('multiple-machines');
  // The agent's own page: its address with Copy stands in ⋯, About this agent (t-16001).
  const openAbout = async (id) => {
    await page.evaluate(to => { window.location.hash = `#/agent/${encodeURIComponent(to)}`; }, id);
    await page.locator('.focus-agent-head button[aria-label^="Actions for"]').click();
    await page.locator('[role=menuitem][data-label="About this agent"]').click();
    await page.locator('[data-agent-about]').getByText(id, { exact: true }).first().waitFor();
  };
  const closeAbout = async () => {
    await page.keyboard.press('Escape');
    await page.locator('[data-agent-about]').waitFor({ state: 'detached' });
  };
  await openAbout(first);
  await page.getByRole('button', { name: `Copy agent address ${first}`, exact: true }).click();
  await page.waitForFunction(label => [...document.querySelectorAll('button')].some(button => button.getAttribute('aria-label') === label && button.textContent === 'Copied'), `Copy agent address ${first}`);
  await closeAbout();
  await openAbout(second);
  const nextCopy = page.getByRole('button', { name: `Copy agent address ${second}`, exact: true });
  await nextCopy.waitFor();
  check(await nextCopy.innerText() === 'Copy', 'switching focused agents clears the previous address copy status');
  await closeAbout();
  // Clipboard refusal must still leave the selectable address and useful instructions: About this agent says so beside it. The
  // browser refuses both ways the window copies: the clipboard API and the copy command it falls back to (t-5567).
  await page.evaluate(() => {
    Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText: async () => { throw new Error('test refusal'); } } });
    document.execCommand = () => false;
  });
  await openAbout(first);
  await page.getByRole('button', { name: `Copy agent address ${first}`, exact: true }).click();
  await page.getByText('Copy failed. Select the address and copy it manually.', { exact: true }).waitFor();
  check(true, 'clipboard refusal retains a selectable address and manual-copy instructions');
  await page.goto(`${origin}/#/`);
  await page.reload();
  const reloaded = await paneMenu(first);
  await reloaded.getByRole('menuitem', { name: 'Copy agent address', exact: true }).waitFor();
  await page.keyboard.press('Escape');
  check(await page.locator('aside section[data-machine-id]').count() === 2, 'snapshot reload preserves machine identity and session addresses');
  // The cards are keyed by enrollment ID even when both machines display the same host name: each machine's address opens its own
  // (S3: the Machines place on that machine).
  for (const id of ['laptop', 'desktop']) {
    await page.goto(`${origin}/#/machines/${id}`);
    await page.locator(`main article#machine-${id}`).waitFor();
  }
  check(true, 'machine details expose enrollment identities separately from host names');
  await page.addInitScript(() => Object.defineProperty(navigator, 'language', { get: () => 'tr-TR' }));
  // Back to the panes: the window now remembers Machines as its place (S3).
  await page.goto(`${origin}/#/agents`);
  await page.reload();
  await (await paneMenu(first, /^Bölme seçenekleri: /)).getByRole('menuitem', { name: 'Ajan adresini kopyala', exact: true }).waitFor();
  await page.keyboard.press('Escape');
  check(await page.locator('main section header strong').evaluateAll(names => names.every(name => name.getBoundingClientRect().width > 50)),
    'localized pane headers keep agent names readable beside the actions');
  await capture('multiple-machines-turkish');
  check(true, 'Turkish agent addresses and copy actions render in both themes');
  desktop.stop();
  await page.locator('aside section[data-machine-id="desktop"]').getByText('Çevrimdışı', { exact: true }).waitFor({ state: 'attached' });
  check(await page.locator('aside section[data-machine-id="laptop"]').getByText('Çevrimiçi', { exact: true }).count() === 1,
    'disconnecting one same-named node never marks the other node offline');
  check(errors.length === 0, 'no browser errors');
} catch (e) {
  console.error(e.stack || e); if (stack) console.error((await stack.page.locator('body').innerText()).slice(0, 4000));
  process.exitCode = 1;
} finally { await stack?.close(); }
