// ADR-0057 end to end (t-6434, RM-21): an agent's "more like this" helper permission is shown, with Revoke, where the agent is opened,
// against a real hub and node with fake agents (agora-fake-agent). No real coding agent or account is used.
// - An agent asks to start a helper; the owner answers in the window with More like this (up to 3 without asking) and Allow.
// - The agent's view, opened from its address and from the side list, shows "Can still start 2 … without asking in" with Revoke.
// - On a phone (390 × 844, t-6496) the agent's screen shows the line too, inside the screen, its Revoke a finger (44 px) tall.
// - Revoke ends it: the line goes, and the agent's next start asks again.
// - Each check prints `ok` or `FAIL`. Exits 1 if any check failed.
// Needs the normal browser-harness prerequisites. AGORA_TEST_WEB names a built web folder (else apps/web/dist).
// AGORA_SCREENSHOTS=<dir> also saves screenshots of the agent's view in both themes.
import './own-git.mjs';
import { spawn } from 'node:child_process';
import { mkdirSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { createInterface } from 'node:readline';
import { relaySocket, startStack } from './browser-harness.mjs';
import { goPlace, pressAnswer } from './e2e-frame.mjs';

let failed = 0;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed++; };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

function mesh(bin, env, socket) {
  const child = spawn(bin, ['mesh', 'stdio', '--socket', socket], { env, stdio: ['pipe', 'pipe', 'ignore'] });
  const pending = new Map();
  let next = 0;
  createInterface({ input: child.stdout }).on('line', (line) => {
    const reply = JSON.parse(line);
    const p = pending.get(reply.id);
    if (p) { pending.delete(reply.id); clearTimeout(p.timer); reply.error ? p.reject(new Error(JSON.stringify(reply.error))) : p.resolve(reply.result); }
  });
  const call = (method, params, ms = 30000) => new Promise((resolve, reject) => {
    const id = ++next;
    const timer = setTimeout(() => { pending.delete(id); reject(new Error(`${method} timed out`)); }, ms);
    pending.set(id, { resolve, reject, timer });
    child.stdin.write(JSON.stringify({ jsonrpc: '2.0', id, method, params }) + '\n');
  });
  return {
    init: () => call('initialize', { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'e2e-helper-grant-revoke', version: '1' } }),
    tool: async (name, args, ms) => {
      const r = await call('tools/call', { name, arguments: args }, ms);
      const text = r.content.find((c) => c.type === 'text')?.text ?? 'null';
      let value; try { value = JSON.parse(text); } catch { value = text; }
      return { error: !!r.isError, value };
    },
    close: () => child.kill(),
  };
}

const clients = [];
let stack;
try {
  stack = await startStack({ meshRelay: true, ...(process.env.AGORA_TEST_WEB ? { web: process.env.AGORA_TEST_WEB } : {}) });
  const { page, run, bin, env, home, proj, origin } = stack;
  page.setDefaultTimeout(15000);
  const fake = join(dirname(bin), 'agora-fake-agent');
  writeFileSync(join(home, 'manifests/fake-acp.toml'), `kind = "fake-acp"\ndisplay_name = "Fake ACP agent"\nversion = "1"\nmin_engine = 1\n[structured]\nacp = { argv = [${JSON.stringify(fake)}, "--acp", "--relay-session"] }\n`);
  run(['project', 'init', '--cwd', proj]);
  const parent = run(['agent', 'start', 'shell', '--cwd', proj]).match(/agent-\d+/)?.[0];
  check(!!parent, `an agent runs on laptop (${parent})`);
  await page.goto(`${origin}/#/`);
  const ms = mesh(bin, env, await relaySocket(home, parent));
  clients.push(ms);
  await ms.init();

  // The owner answers its start with More like this.
  const asked = ms.tool('agent_start', { kind: 'fake-acp', prompt: 'help with the tests' }, 120000);
  await page.getByText(/asks to start a fake-acp/).first().waitFor({ timeout: 30000 });
  const later = page.locator('.attention-card').getByRole('button', { name: 'Later', exact: true });
  await sleep(500);
  if (await later.count()) await later.first().click();
  await page.getByRole('button', { name: /^Review: read the whole request from/ }).locator('visible=true').first().click();
  const review = page.locator('[data-review-dialog]');
  await review.getByRole('radio', { name: 'More like this' }).or(review.getByRole('button', { name: 'More like this' })).first().click();
  const moreText = await review.locator('[data-grant-more]').textContent();
  await pressAnswer(review.getByRole('button', { name: 'Allow', exact: true }).and(page.locator(':enabled')));
  const helper = await asked.catch((e) => ({ error: true, value: e.message }));
  check(!helper.error && /agent-\d+/.test(helper.value?.agent_id ?? ''), `More like this + Allow: the helper started (${moreText}; ${JSON.stringify(helper.value)})`);

  // The agent's view shows what it may still start, with Revoke.
  const grants = page.locator('[aria-label="Helper permissions"]');
  const shots = process.env.AGORA_SCREENSHOTS;
  const shoot = async (name) => {
    if (!shots) return;
    mkdirSync(shots, { recursive: true });
    for (const theme of ['dark', 'light']) {
      await page.emulateMedia({ colorScheme: theme });
      await page.waitForFunction((t) => document.documentElement.dataset.theme === t, theme);
      await page.waitForTimeout(300);
      await page.screenshot({ path: join(shots, `helper-grant-${name}-${theme}.png`), animations: 'disabled' });
    }
    await page.emulateMedia({ colorScheme: null });
  };
  await page.goto(`${origin}/#/agent/${encodeURIComponent(`laptop/${parent}`)}`);
  // t-6495: the line names the kind as the machine lists it (its manifest's display name), not by its id.
  await grants.waitFor({ timeout: 20000 }).catch(() => {});
  await page.waitForFunction(() => /Fake ACP agent/.test(document.querySelector('[aria-label="Helper permissions"]')?.textContent ?? ''), null, { timeout: 10000 }).catch(() => {});
  const line = (await grants.textContent().catch(() => '')) ?? '';
  check(/Can still start 2 Fake ACP agent without asking in/.test(line), `the agent's view, opened from its address, shows what it may still start, named as its machine names it (${line})`);
  await shoot('view');
  // t-12691: the figure's breakdown says how many helpers run, which its figures leave out.
  await page.locator('[data-agent-use-figure]').locator('visible=true').first().click({ timeout: 60000 });
  const helpersLine = page.locator('[data-agent-use-breakdown] [data-agent-use-helpers]');
  const counted = await helpersLine.textContent({ timeout: 10000 }).catch(() => '');
  check(counted === '1 running, not counted above', `the agent's figures say one helper runs beside them (${counted})`);
  await shoot('use');
  await page.keyboard.press('Escape');
  await page.goto(`${origin}/#/`);
  await sleep(800);
  // The agent's own row in the Agents place's side list (keyed by its address), not its helper's: a press shows it in the layout's pane
  // (it may already be open in a tab behind its helper's, so pressed is not enough; the row the pane shows is the current one).
  const row = page.locator(`[data-agent-row="laptop/${parent}"]`);
  const openRow = async () => {
    await goPlace(page, 'Agents');
    if (await row.first().getAttribute('aria-current') !== 'true') await row.first().click();
  };
  await openRow();
  check(await grants.waitFor({ timeout: 20000 }).then(() => true, () => false), 'opened from the side list, its pane shows it too');
  await shoot('pane');

  // t-6496: the phone's agent screen shows it too, Revoke a finger tall, nothing past the screen.
  const desk = page.viewportSize();
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto(`${origin}/#/agent/${encodeURIComponent(`laptop/${parent}`)}`);
  const onPhone = await grants.waitFor({ timeout: 20000 }).then(() => true, () => false);
  const fit = onPhone ? await grants.evaluate((el) => {
    const b = el.querySelector('button')?.getBoundingClientRect();
    return { phone: !!document.querySelector('.phone'), right: el.getBoundingClientRect().right, screen: innerWidth, h: b?.height ?? 0, w: b?.width ?? 0, wide: document.documentElement.scrollWidth > innerWidth };
  }) : undefined;
  check(!!fit?.phone && fit.right <= fit.screen + 0.5 && !fit.wide && fit.h >= 43.5 && fit.w >= 43.5,
    `on a phone the agent's screen shows it, inside the screen, Revoke a finger tall (${JSON.stringify(fit)})`);
  await shoot('phone');
  if (desk) await page.setViewportSize(desk);
  await page.goto(`${origin}/#/`);
  await sleep(800);
  await openRow();
  await grants.waitFor({ timeout: 20000 });

  // Revoke ends it, and the next start asks again.
  await grants.getByRole('button', { name: 'Revoke' }).first().click();
  check(await grants.waitFor({ state: 'detached', timeout: 20000 }).then(() => true, () => false), 'Revoke ends the permission: the line goes');
  const again = ms.tool('agent_start', { kind: 'fake-acp', prompt: 'one more' }, 60000);
  check(await page.getByText(/asks to start a fake-acp/).first().waitFor({ timeout: 30000 }).then(() => true, () => false), 'the next start asks again');
  void again.catch(() => {});
} catch (e) {
  console.log(`FAIL ${e.stack ?? e}`);
  failed++;
} finally {
  for (const c of clients) c.close();
  await stack?.close();
}
console.log(failed ? `${failed} check(s) failed` : 'all checks passed');
process.exit(failed ? 1 : 0);
