// t-16920: Character fills eight ninths of the existing avatar; Logo and Emoji keep their sizes.
// Uses the real window with fake adapters, never installed coding agents. See browser-harness.mjs.
import { mkdirSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { startStack, root } from './browser-harness.mjs';
import { goPlace } from './e2e-frame.mjs';

const binary = process.env.AGORA_TEST_BINARY ?? process.env.AGORA_PERF_BIN;
const fake = join(binary ? dirname(binary) : join(root, 'target/debug'), `agora-fake-agent${process.platform === 'win32' ? '.exe' : ''}`);
const shots = process.env.AGORA_SCREENSHOTS && resolve(process.env.AGORA_SCREENSHOTS);
if (shots) mkdirSync(shots, { recursive: true });
const samples = [['codex', 'Codex'], ['registry-kimchi', 'Kimchi'], ['registry-devin', 'Devin']];
const manifests = Object.fromEntries(samples.map(([kind, name]) => [kind + '.toml',
  `kind = ${JSON.stringify(kind)}\ndisplay_name = ${JSON.stringify(name)}\nversion = "1"\nmin_engine = 1\n[adapter]\ncommand = ${JSON.stringify([fake, '--adapter'])}\n`]));
const result = { checks: [], errors: [] };
const seen = new Set();
const near = (a, b) => Math.abs(a - b) <= 0.1;
let stack;

try {
  stack = await startStack({ manifests, groupBy: 'project', shellLaunch: [process.execPath, '-e', 'setTimeout(() => {}, 600000)'] });
  const { page, run, proj, origin } = stack;
  page.setDefaultTimeout(15000);
  let agent;
  for (const [kind] of samples) {
    const id = run(['agent', 'start', kind, '--cwd', proj]).match(/agent-\d+/)?.[0];
    if (!id) throw new Error(`No fixture agent for ${kind}`);
    if (kind === 'registry-kimchi') agent = id;
  }
  await page.context().addInitScript(() => { localStorage.setItem('ui.language', 'tr'); localStorage.removeItem('agora.theme'); });
  await page.reload();

  const check = async (mode, theme, view, scope = page) => {
    const entries = await scope.locator('.kit-avatar').evaluateAll((avatars) => avatars.filter((a) => {
      const r = a.getBoundingClientRect();
      return r.width > 0 && r.height > 0 && getComputedStyle(a).visibility !== 'hidden';
    }).map((a) => {
      const child = a.querySelector('.kit-avatar__icon, .kit-avatar__emoji');
      const box = a.getBoundingClientRect(), mark = child?.getBoundingClientRect();
      const css = child && getComputedStyle(child);
      const ring = a.closest('.state-ring')?.getBoundingClientRect();
      const size = a.classList.contains('kit-avatar--s') ? 18 : a.classList.contains('kit-avatar--l') ? 36 : 28;
      return { size, avatar: parseFloat(getComputedStyle(a).width), width: css && parseFloat(css.width), font: css && parseFloat(css.fontSize),
        look: child?.getAttribute('data-agent-look'), ring: ring?.width,
        inside: !!mark && mark.left >= box.left - 0.1 && mark.top >= box.top - 0.1 && mark.right <= box.right + 0.1 && mark.bottom <= box.bottom + 0.1 };
    }));
    if (!entries.length) throw new Error(`${view}: no visible avatars`);
    for (const item of entries) {
      if (!near(item.avatar, item.size)) throw new Error(`${view}: enclosing avatar changed (${item.avatar}, expected ${item.size})`);
      // Some providers have no logo: their existing letter fallback is valid, and its enclosing size is checked above.
      if (mode === 'logo' && item.width == null) continue;
      if (mode === 'emoji') {
        const font = item.size === 18 ? 14 : item.size === 36 ? 28 : 20;
        if (item.look !== 'emoji' || !near(item.font, font)) throw new Error(`${view}: Emoji size changed`);
      } else {
        const width = item.size * (mode === 'character' ? 8 / 9 : 0.62);
        if (!near(item.width, width)) throw new Error(`${view}: ${mode} mark is ${item.width}px; expected ${width}px in the existing ${item.size}px avatar`);
        if (mode === 'character' && item.look !== 'character') throw new Error(`${view}: Character is not selected`);
        if (!item.inside) throw new Error(`${view}: mark extends beyond its avatar`);
      }
      if (item.ring && !near(item.ring, item.size === 18 ? 24 : item.size === 36 ? 44 : 34)) throw new Error(`${view}: state ring changed`);
      if (mode === 'character') seen.add(item.size);
    }
    result.checks.push({ mode, theme, view, entries });
    if (shots) await page.screenshot({ path: join(shots, `character-size-${mode}-${view}-${theme}.png`), animations: 'disabled' });
  };

  for (const theme of ['dark', 'light']) {
    await page.emulateMedia({ colorScheme: theme, reducedMotion: 'reduce' });
    // Character runs first so the unmodified tree fails on its small mark, before other places are walked.
    for (const [index, mode] of [[1, 'character'], [0, 'logo'], [2, 'emoji']]) {
      await page.setViewportSize({ width: 1440, height: 900 });
      // Geometry consumes the saved preference; the Settings control is covered by reachable.json.
      await page.evaluate(value => localStorage.setItem('agora.agent.look.v1', value), mode);
      await page.goto(`${origin}/#/`);
      await page.reload();
      await goPlace(page, 'Ajanlar');
      await page.waitForFunction(t => document.documentElement.dataset.theme === t, theme);
      await page.waitForTimeout(250);
      const rows = page.locator('[data-region="sidebar"] [data-agent-row]');
      await rows.first().waitFor();
      if (mode !== 'logo') await page.locator(`[data-agent-look="${mode}"]`).first().waitFor();
      const heights = await rows.evaluateAll(els => els.map(e => e.getBoundingClientRect().height));
      if (heights.some(h => !near(h, 43))) throw new Error(`List row changed: ${heights.join(', ')}`);
      await check(mode, theme, 'list', page.locator('[data-region="sidebar"]'));
      await check(mode, theme, 'tabs-and-pane');
      await page.goto(`${origin}/#/agent/${encodeURIComponent(`laptop/${agent}`)}`);
      await page.locator('.kit-avatar--l').waitFor();
      await check(mode, theme, 'conversation');
      await page.setViewportSize({ width: 390, height: 844 });
      await page.goto(`${origin}/#/agents`);
      await page.locator('.phone').waitFor();
      const agents = page.locator('[data-phone-tab=agents]');
      if (await agents.getAttribute('aria-current') !== 'page') await agents.click();
      await page.locator('.phone [data-agent-row] .kit-avatar').first().waitFor();
      await check(mode, theme, 'phone-agents', page.locator('.phone'));
      await page.locator('[data-phone-tab=home]').click();
      await page.locator('.phone .kit-avatar:not(.kit-avatar--s):not(.kit-avatar--l)').first().waitFor();
      await check(mode, theme, 'phone-home', page.locator('.phone'));
    }
  }
  if ([18, 28, 36].some(size => !seen.has(size))) throw new Error(`Missing Character avatar size: ${[...seen].join(', ')}`);
  result.errors = stack.errors;
  if (result.errors.length) throw new Error(`Page errors: ${result.errors.join('; ')}`);
  console.log(`ok Character fits 18 / 28 / 36 px avatars in both themes; Logo, Emoji, state rings and list rows retain their dimensions (${result.checks.length} views)`);
} catch (error) {
  result.failure = error.message;
  console.error(error.message);
  if (shots && stack?.page) await stack.page.screenshot({ path: join(shots, 'character-size-failure.png'), animations: 'disabled' }).catch(() => {});
  process.exitCode = 1;
} finally {
  await stack?.close();
  if (shots) writeFileSync(join(shots, 'character-size-results.json'), JSON.stringify(result, null, 2));
}
