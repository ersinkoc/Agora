// t-16176: the conversation may change, the decision must not. Only the harness's two fake agents.
// Use the normal browser-harness build. One session reports a no-ask mode; the other remembers
// one answer. A real request still arrives in each. No live accounts, browser profile or agent.
import assert from 'node:assert/strict';
import { pressAnswer } from './e2e-frame.mjs';
import { writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { openConversation } from './e2e-conversation-shared.mjs';
import { tabKey, startStack } from './browser-harness.mjs';

const words = {
  en: { deny: 'Deny', allow: 'Allow', review: 'Review and decide', ask: 'wants to run a command', free: 'Runs without asking', less: 'Asks less' },
  tr: { deny: 'Reddet', allow: 'İzin ver', review: 'İncele ve karar ver', ask: 'bir komut çalıştırmak istiyor', free: 'Onay istemeden çalışır', less: 'Daha az sorar' },
};

// Visibility alone also passes for a button behind the composer or outside a scrolling card.
// Check before Playwright has a chance to scroll anything into view.
async function exposed(locator, what, sheet = false) {
  const box = await locator.evaluate((el, sheet) => {
    const { left, right, top, bottom, width, height } = el.getBoundingClientRect();
    // A phone sheet intentionally catches outside taps. Its transparent dismiss layer may
    // intercept a press while open; the menu itself must not overlap the answers.
    const seen = [0.2, 0.5, 0.8].every(x => {
      const hit = document.elementsFromPoint(left + width * x, top + height / 2)
        .find(node => !sheet || !node.matches('[data-menu-scrim]'));
      return el.contains(hit);
    });
    return { left, right, top, bottom, height, seen: seen && left >= 0 && top >= 0 && right <= innerWidth + 1 && bottom <= innerHeight + 1
      && width > 0 && height > 0 && el.checkVisibility({ opacityProperty: true, visibilityProperty: true }) };
  }, sheet);
  assert.ok(box.seen, what + ' covered or clipped: ' + JSON.stringify(box));
  return box;
}

async function sign(page, selector, text) {
  const mark = page.locator('form ' + selector);
  await mark.waitFor();
  assert.ok((await mark.getAttribute('aria-label'))?.startsWith(text + ':'), text);
  await exposed(mark, text);
  if (selector === '[data-asks-less]') assert.equal(await mark.innerText(), text);
  else await exposed(mark.locator('svg').first(), text + ' icon');
}

// Watch the real guard from insertion, including the 600 ms dwell. A late render may make
// both ready later, but never one before the other, or before the request can be read.
async function watch(page, selector, { deny, allow }) {
  await page.evaluate(({ selector, deny, allow }) => {
    const trace = window.decisionTrace = [];
    const read = () => {
      const pair = [...document.querySelectorAll(selector + ' button')].filter(b => [deny, allow].includes(b.textContent.trim()));
      if (pair.length !== 2) return;
      const state = pair.map(b => b.disabled || b.getAttribute('aria-disabled') === 'true');
      if (trace.length && trace.at(-1).state.join() === state.join()) return;
      trace.push({ at: performance.now(), state });
      if (!state[0] && !state[1]) observer.disconnect();
    };
    const observer = new MutationObserver(read);
    observer.observe(document.body, { childList: true, subtree: true, attributes: true, attributeFilter: ['aria-disabled', 'disabled'] });
  }, { selector, deny, allow });
}

async function decision(page, selector, text, phone) {
  const card = page.locator(selector);
  const buttons = card.locator('.kit-callout__actions button');
  await buttons.first().waitFor();
  assert.deepEqual(await buttons.allTextContents(), [text.deny, text.allow], 'decision order');
  await page.waitForFunction(() => window.decisionTrace.some(x => !x.state[0] && !x.state[1]));
  const trace = await page.evaluate(() => window.decisionTrace);
  assert.deepEqual(trace.map(x => x.state), [[true, true], [false, false]], 'simultaneous readiness');
  assert.ok(trace[1].at - trace[0].at >= 550, 'missing answer dwell: ' + JSON.stringify(trace));
  const title = card.locator('.approval-req__ask');
  const label = (await title.textContent()).replace(/[\u2066-\u2069]/g, '');
  assert.ok(label.startsWith('guide · ') && label.endsWith(' ' + text.ask), label);
  await exposed(title, 'request wording');
  const request = await card.innerText();
  assert.ok(request.includes('run_command') && request.includes('ls'), request);
  const deny = buttons.first(), allow = buttons.last();
  const bounds = async (menu = false) => {
    const d = await exposed(deny, text.deny, menu), a = await exposed(allow, text.allow, menu);
    assert.ok(d.right <= a.left && Math.abs(d.top - a.top) < 2, 'Deny left of Allow');
    const form = await page.locator('form:has(textarea)').first().boundingBox();
    assert.ok(form && Math.max(d.bottom, a.bottom) <= form.y, 'decision above composer');
    for (const obstacle of await page.locator('[data-plan-strip]:visible, [role=menu]:visible').all()) {
      const r = await obstacle.boundingBox();
      if (r) assert.ok([d, a].every(b => b.bottom <= r.y || b.top >= r.y + r.height || b.right <= r.x || b.left >= r.x + r.width),
        'menu or plan covers decision');
    }
    if (phone) assert.ok(Math.min(d.height, a.height) >= 44, 'touch targets');
  };
  await bounds();
  await deny.focus();
  const tab = tabKey();
  await page.keyboard.press(tab);
  assert.ok(await allow.evaluate(el => document.activeElement === el), 'Tab from Deny to Allow');
  await page.keyboard.press(`Shift+${tab}`);
  assert.ok(await deny.evaluate(el => document.activeElement === el), 'Shift+Tab back to Deny');
  return { deny, allow, bounds };
}

if (process.env.PERF_HEADED === '1' || process.env.AGORA_REMOTE_ORIGIN) throw new Error('Local headless harness only');
const stack = await startStack();
try {
  const { page, run, home, proj, bin, errors } = stack;
  page.setDefaultTimeout(15000);
  const fake = join(dirname(bin), process.platform === 'win32' ? 'agora-fake-agent.exe' : 'agora-fake-agent');
  function start(kind, spec) {
    writeFileSync(join(home, 'manifests', kind + '.toml'),
      `kind = "${kind}"\ndisplay_name = "Guide"\nversion = "1"\nmin_engine = 47\n${spec}\n`);
    const id = run(['agent', 'start', kind, '--cwd', proj]).match(/agent-\d+/)?.[0];
    assert.ok(id, kind);
    return id;
  }
  const guide = start('guide', `[structured]\nacp = { argv = ${JSON.stringify([fake, '--acp', '--start-bypass'])} }`);
  const remember = start('remember', `[adapter]\ncommand = ${JSON.stringify([fake, '--adapter', '--scopes'])}`);
  const say = (id, prompt) => run(['agent', 'prompt', id, prompt]);
  // The card can disappear while the node still reports the agent blocked. Never resend a prompt.
  async function settled(id) {
    await page.locator('[data-stop-turn]').waitFor({ state: 'hidden' });
    const deadline = Date.now() + 15000;
    for (;;) {
      const row = run(['agent', 'list']).split('\n').find(line => line.startsWith(id + '\t'));
      const [, , state, running] = row?.trim().split('\t') ?? [];
      if (running === 'running' && (state === 'idle' || state === 'done')) return;
      assert.ok(Date.now() < deadline, 'turn did not finish: ' + row);
      await page.waitForTimeout(100);
    }
  }
  await openConversation(stack, remember, 'en', 1440);
  say(remember, 'ask:read_file|guide.txt');
  await pressAnswer(page.locator('[data-pinned-approvals]').getByRole('button', { name: /^Allow always/ }));
  await sign(page, '[data-asks-less]', words.en.less);
  await settled(remember);
  // One unfinished plan persists in this conversation. The strip appears when its card
  // has scrolled out of view. Widths 476 and 390 both use the phone view today.
  await openConversation(stack, guide, 'en', 1440);
  say(guide, 'plan');
  await page.locator('[data-plan]').first().waitFor();
  await settled(guide);
  // Short turns until the plan's card has left the log, so that the strip stands for it in every layout.
  const planOut = () => page.locator('[data-plan]').first().evaluate(el => el.getBoundingClientRect().bottom < el.closest('[role=log]').getBoundingClientRect().top);
  for (let i = 0; !await planOut(); i++) {
    assert.ok(i < 12, 'the plan stays in sight');
    say(guide, 'hello');
    await settled(guide);
  }
  for (const [lang, text] of Object.entries(words)) {
    for (const width of [1440, 476, 390, 'pane']) {
      const phone = width === 476 || width === 390;
      const selector = phone ? '.phone-asks .phone-req' : '[data-pinned-approvals]';
      await openConversation(stack, guide, lang, width);
      for (const scheme of ['light', 'dark']) {
        console.log(lang, width, scheme);
        await page.emulateMedia({ colorScheme: scheme });
        await page.waitForFunction(t => document.documentElement.dataset.theme === t, scheme);
        await sign(page, '[data-no-ask]', text.free);
        await watch(page, selector, text);
        say(guide, 'ask');
        if (phone) {
          const review = page.locator('.phone-dock').getByRole('button', { name: text.review, exact: true });
          await review.waitFor();
          await exposed(review, text.review);
          assert.equal(await page.locator(selector + ' .kit-callout__actions button').count(), 0);
          await review.click();
        }
        const { deny, allow, bounds } = await decision(page, selector, text, phone);
        await page.locator('[data-plan-strip]').waitFor();
        await bounds();
        await sign(page, '[data-no-ask]', text.free);
        await page.locator('form').getByRole('button', { name: /Bypass Permissions/ }).first().click();
        await page.locator('[role=menu]').first().waitFor();
        await page.locator('[role=menu]').first().evaluate(async el => {
          await Promise.all(el.getAnimations().map(a => a.finished.catch(() => {})));
        });
        await bounds(phone);
        await page.keyboard.press('Escape');
        await page.locator('[role=menu]').first().waitFor({ state: 'hidden' });
        await bounds();
        // Exactly one press on the actual decision. Phone ACP first takes one review press.
        // Confirm the verdict, not just the disappearance of a card.
        const yes = scheme === 'dark';
        const outcome = page.locator(yes ? '[data-permission=approved]' : '[data-permission=denied]');
        const before = await outcome.count();
        await pressAnswer((yes ? allow : deny));
        await outcome.nth(before).waitFor();
        await page.locator(selector).waitFor({ state: 'hidden' });
        await settled(guide);
      }
      await openConversation(stack, remember, lang, width);
      say(remember, 'ask:run_command|ls');
      const dock = page.locator(phone ? '.phone-dock' : '[data-pinned-approvals]');
      const deny = dock.getByRole('button', { name: text.deny, exact: true });
      await deny.waitFor();
      for (const scheme of ['dark', 'light']) {
        await page.emulateMedia({ colorScheme: scheme });
        await page.waitForFunction(t => document.documentElement.dataset.theme === t, scheme);
        await sign(page, '[data-asks-less]', text.less);
        const left = await exposed(deny, text.deny);
        const right = await exposed(dock.getByRole('button', { name: text.allow, exact: true }), text.allow);
        assert.ok(left.right <= right.left, 'Deny before Allow on the remembered session');
        if (phone) assert.ok(left.top >= (await page.locator('form textarea').first().boundingBox()).y, 'short request docked');
      }
      await pressAnswer(deny);
      await deny.waitFor({ state: 'hidden' });
      await settled(remember);
    }
  }
  assert.deepEqual(errors, []);
  console.log('conversation permissions: all ok');
} finally {
  await stack.close();
}
