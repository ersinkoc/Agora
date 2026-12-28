// t-11614 (agent-272's read at 1440): the "N things need you" banner keeps clear of an open chat's foot. One agent's request is pinned
// above the composer of its open chat and another agent's request waits too, so the banner counts one thing; its box crosses neither
// the pinned card nor the composer, at 1440 and 1280 wide, in English and Turkish (longer words make a wider banner). The fake agent's
// adapter (agora-fake-agent --adapter) asks for permission when a prompt says `ask:`. See browser-harness.mjs for prerequisites.
import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { startStack } from './browser-harness.mjs';

const failures = [];
const fail = (msg) => { failures.push(msg); console.log(`FAIL ${msg}`); };
const ok = (msg) => console.log(`ok   ${msg}`);
const stack = await startStack({ fresh: true });
try {
  const { page, run, home, proj, origin, bin, errors } = stack;
  page.setDefaultTimeout(15000);
  const fake = join(dirname(bin), `agora-fake-agent${process.platform === 'win32' ? '.exe' : ''}`);
  writeFileSync(join(home, 'manifests/asking.toml'),
    `kind = "asking"\ndisplay_name = "Asking fixture"\nversion = "1"\nmin_engine = 1\n[adapter]\ncommand = ${JSON.stringify([fake, '--adapter', '--scopes'])}\n`);
  const start = () => { const id = run(['agent', 'start', 'asking', '--cwd', proj]).match(/agent-\d+/)?.[0]; assert.ok(id); return encodeURIComponent(`laptop/${id}`); };
  const [first, second] = [start(), start()];
  // The banner, not the floating card: the card would stand over the window instead.
  await page.context().addInitScript(() => { try { localStorage.setItem('agora.attention.mode', 'banner'); } catch { /* the default then */ } });
  const ask = async (agent, words) => {
    await page.goto(`${origin}/#/agent/${agent}`);
    const input = page.locator('form textarea');
    await input.waitFor();
    await input.fill(`ask:run_command ${words}`);
    await page.getByRole('button', { name: 'Send', exact: true }).click();
    await page.locator('[data-pinned-approvals]').getByRole('button', { name: /^Allow$/ }).first().waitFor();
  };
  await ask(second, 'echo second');
  await ask(first, 'echo first');

  for (const [width, height, lang] of [[1440, 900, 'en'], [1440, 900, 'tr'], [1280, 800, 'en']]) {
    const where = `${width} px ${lang}`;
    await page.setViewportSize({ width, height });
    await page.evaluate((l) => localStorage.setItem('ui.language', l), lang);
    await page.goto(`${origin}/#/agent/${first}`);
    await page.reload();
    await page.locator('[data-pinned-approvals]').getByRole('button').first().waitFor();
    await page.locator('.attention-banner').waitFor();
    // The banner follows the composer's measure within a frame or two.
    await page.waitForTimeout(400);
    const m = await page.evaluate(() => {
      const box = (el) => { if (!el) return null; const b = el.getBoundingClientRect(); return { l: b.left, t: b.top, r: b.right, b: b.bottom }; };
      const card = document.querySelector('[data-pinned-approvals]');
      return { banner: box(document.querySelector('.attention-banner')), card: box(card), form: box(card?.parentElement?.querySelector(':scope > form') ?? null),
        count: document.querySelector('.attention-banner')?.textContent ?? '' };
    });
    const crosses = (a, b) => !!a && !!b && a.l < b.r - 0.5 && a.r > b.l + 0.5 && a.t < b.b - 0.5 && a.b > b.t + 0.5;
    const fmt = (b) => b ? `${Math.round(b.l)},${Math.round(b.t)}–${Math.round(b.r)},${Math.round(b.b)}` : 'none';
    if (!m.banner || !m.card || !m.form) fail(`${where}: banner ${fmt(m.banner)}, card ${fmt(m.card)}, composer ${fmt(m.form)}: one is missing`);
    else if (crosses(m.banner, m.card)) fail(`${where}: the banner ${fmt(m.banner)} lies on the pinned request ${fmt(m.card)}`);
    else if (crosses(m.banner, m.form)) fail(`${where}: the banner ${fmt(m.banner)} lies on the composer ${fmt(m.form)}`);
    else if (m.banner.t < 0) fail(`${where}: the banner ${fmt(m.banner)} is pushed off the window`);
    else ok(`${where}: "${m.count.trim()}" at ${fmt(m.banner)}, clear of the pinned request ${fmt(m.card)} and the composer ${fmt(m.form)}`);
    // AGORA_SCREENSHOTS=<dir>: the chat's foot with the banner, in both themes, for a person to look at.
    if (process.env.AGORA_SCREENSHOTS) {
      mkdirSync(process.env.AGORA_SCREENSHOTS, { recursive: true });
      for (const scheme of ['dark', 'light']) {
        await page.emulateMedia({ colorScheme: scheme });
        await page.waitForTimeout(150);
        await page.screenshot({ path: join(process.env.AGORA_SCREENSHOTS, `banner-clear-${width}-${lang}-${scheme}.png`) });
      }
      await page.emulateMedia({ colorScheme: null });
    }
  }
  // t-16363: the banner follows a composer that grows and the one of another agent, and none of it writes a custom property on the
  // page's root, which would style the whole page anew at every pick.
  await page.goto(`${origin}/#/agent/${first}`);
  await page.locator('.attention-banner').waitFor();
  await page.evaluate(() => {
    window.__rootWrites = [];
    const set = CSSStyleDeclaration.prototype.setProperty, remove = CSSStyleDeclaration.prototype.removeProperty, rootStyle = document.documentElement.style;
    CSSStyleDeclaration.prototype.setProperty = function (name, ...rest) { if (this === rootStyle && name.startsWith('--')) window.__rootWrites.push(`set ${name}`); return set.call(this, name, ...rest); };
    CSSStyleDeclaration.prototype.removeProperty = function (name) { if (this === rootStyle && name.startsWith('--')) window.__rootWrites.push(`remove ${name}`); return remove.call(this, name); };
  });
  const gap = () => page.evaluate(() => {
    const banner = document.querySelector('.attention-banner')?.getBoundingClientRect();
    const form = document.querySelector('form:has(textarea)')?.getBoundingClientRect();
    return { banner: banner && Math.round(banner.bottom), form: form && Math.round(form.top) };
  });
  const follows = async (words) => {
    await page.waitForTimeout(400);
    const at = await gap();
    if (!at.banner || !at.form || at.banner > at.form) fail(`${words}: the banner ends at ${at.banner}, the composer begins at ${at.form}`);
    else ok(`${words}: the banner ends at ${at.banner}, over the composer at ${at.form}`);
  };
  const input = page.locator('form textarea');
  await input.waitFor();
  await input.fill(Array.from({ length: 6 }, (_, i) => `line ${i + 1}`).join('\n'));
  await follows('a composer grown to six lines');
  await input.fill('');
  await page.evaluate((id) => { window.__form = document.querySelector('form textarea'); location.hash = `#/agent/${id}`; }, second);
  await page.waitForFunction(() => { const now = document.querySelector('form textarea'); return now && now !== window.__form; });
  await follows('another agent picked');
  // `--toast-end` belongs to the shell's right column (toastRoom.ts), which a pick does not take away.
  const clearWrites = (await page.evaluate(() => window.__rootWrites)).filter((w) => !w.endsWith(' --toast-end'));
  if (clearWrites.length) fail(`the page's root was written ${clearWrites.length} times: ${[...new Set(clearWrites)].join(', ')}`);
  else ok("no custom property was written on the page's root at a pick");
  assert.deepEqual(errors, []);
} finally {
  await stack.close();
}
if (failures.length) { console.log(`banner clear: ${failures.length} failed`); process.exit(1); }
console.log('PASS: the Needs you banner keeps clear of a pinned request and its composer.');
