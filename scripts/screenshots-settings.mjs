// Settings audit shots (t-5516): every Settings section of a real window (the browser harness's throw-away hub and node) at 1440,
// 1024 and phone width, both themes, with each section's text, targets under 24 px (44 on the phone), cut text and a page wider than
// the window in report-<engine>.json beside the shots. The phone width here has no touch pointer, so its 44 px counts overstate: the
// window's `pointer: coarse` rule grows controls to 44 px on a touch screen (measure the phone with e2e-phone-frame.mjs's context).
// Needs `cargo build -p agora -p agora-fake-agent` and a built apps/web/dist.
//   PW_DIR=<dir with node_modules/playwright-core> CHROME=<chromium> node scripts/screenshots-settings.mjs <out dir>
//   E2E_ENGINE=webkit … (1440 only)
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { startStack } from './browser-harness.mjs';

const [out = 'settings-shots'] = process.argv.slice(2);
const engine = process.env.E2E_ENGINE === 'webkit' ? 'webkit' : 'chromium';
const SECTIONS = ['appearance', 'notifications', 'terminal', 'keyboard', 'agents', 'helpers', 'shared', 'plugins', 'sign-in', 'devices', 'advanced'];
const SIZES = engine === 'webkit' ? [[1440, 900]] : [[1440, 900], [1024, 768], [390, 844]];
mkdirSync(out, { recursive: true });

const measure = (phone) => {
  const min = phone ? 44 : 24;
  const main = document.querySelector('[data-settings-section]') ?? document.body;
  const visible = (el) => { const r = el.getBoundingClientRect(); const s = getComputedStyle(el); return r.width > 0 && r.height > 0 && s.visibility !== 'hidden' && s.display !== 'none'; };
  const label = (el) => (el.getAttribute('aria-label') || el.textContent || el.getAttribute('title') || el.tagName).trim().replace(/\s+/g, ' ').slice(0, 60);
  const small = [...document.querySelectorAll('button, a[href], input:not([type=hidden]), select, summary, [role=radio], [role=tab], [role=switch], [role=checkbox]')]
    .filter((el) => visible(el) && main.contains(el))
    .map((el) => { const r = el.getBoundingClientRect(); return { what: label(el), w: Math.round(r.width), h: Math.round(r.height) }; })
    .filter((t) => t.h < min || t.w < min);
  const cut = [...main.querySelectorAll('*')].filter((el) => visible(el) && el.children.length === 0 && el.textContent.trim() && el.scrollWidth > el.clientWidth + 1 && ['hidden', 'clip'].includes(getComputedStyle(el).overflowX))
    .map((el) => el.textContent.trim().slice(0, 80));
  return {
    section: main.getAttribute('data-settings-section'),
    text: main.innerText.trim(),
    small, cut,
    wide: document.documentElement.scrollWidth > innerWidth,
    height: main.scrollHeight,
  };
};

let stack;
const report = [];
try {
  stack = await startStack({ binary: process.env.AGORA_TEST_BINARY });
  const { page, origin, errors } = stack;
  page.setDefaultTimeout(15000);
  for (const [w, h] of SIZES) {
    await page.setViewportSize({ width: w, height: h });
    const phone = w < 700;
    for (const id of SECTIONS) {
      await page.goto(`${origin}/#/device/${id}`);
      await page.waitForTimeout(900);
      for (const theme of ['dark', 'light']) {
        await page.emulateMedia({ colorScheme: theme });
        await page.waitForTimeout(250);
        const m = await page.evaluate(measure, phone);
        const name = `settings-${id}-${engine}-${w}-${theme}.png`;
        await page.screenshot({ path: join(out, name), animations: 'disabled', fullPage: false });
        // The whole section too, when it is taller than the screen.
        const tall = await page.$('[data-settings-section]');
        if (tall && theme === 'dark' && m.height > h - 120) await tall.screenshot({ path: join(out, `settings-${id}-${engine}-${w}-full.png`), animations: 'disabled' }).catch(() => {});
        report.push({ id, engine, w, theme, ...m });
        console.log(`${id} ${w} ${theme}: shown=${m.section} small=${m.small.length} cut=${m.cut.length} wide=${m.wide}`);
      }
    }
  }
  writeFileSync(join(out, `report-${engine}.json`), JSON.stringify({ errors, report }, null, 2));
  console.log('page errors:', errors.length);
} finally {
  await stack?.close();
}
