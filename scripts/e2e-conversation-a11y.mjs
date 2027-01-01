// t-16191. One fresh local fake conversation per viewport and language. Run with browser-harness
// prerequisites including axe-core. Each failure names its state so two revisions can be compared.
import assert from 'node:assert/strict';
import { pressAnswer } from './e2e-frame.mjs';
import { writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { tabKey, startStack, checkA11y } from './browser-harness.mjs';
import { openConversation } from './e2e-conversation-shared.mjs';

// The fake's plan has a short diff and a two-word answer. Extend only those fixtures on the
// agent side of the bridge, so the real transcript parser, renderer and controls stay in use.
function fixture() {
  const agent = require('node:child_process').spawn(process.argv[2], ['--acp'], { stdio: ['inherit', 'pipe', 'inherit'] });
  const path = 'src/' + 'long_filename_'.repeat(15) + '.rs';
  const code = 'const value = "' + 'x'.repeat(350) + '";';
  const answer = ['> A quotation', '', '- First', '- Second', '', '| Key | Value |', '| --- | --- |',
    '| Name | ' + 'y'.repeat(220) + ' |', '', '```js', code, '```', '', ...Array.from({ length: 15 }, (_, i) => 'Paragraph ' + i + '\n')].join('\n');
  require('node:readline').createInterface({ input: agent.stdout }).on('line', line => {
    const message = JSON.parse(line);
    const u = message.params?.update;
    if (u?.toolCallId === 't2') {
      u.rawInput.path = u.content[0].path = path;
      console.log(JSON.stringify(message));
      message.params.update = { sessionUpdate: 'tool_call', toolCallId: 'failed', title: 'read missing.rs',
        kind: 'read', status: 'failed', content: [{ type: 'content', content: { type: 'text', text: 'Missing file' } }] };
    }
    if (u?.content?.text === 'hello ') u.content.text = answer;
    console.log(JSON.stringify(message));
  });
}

// None since t-16001. A new target for the same rule is still a failure. Drop a rule as soon as its last case passes.
const known = new Map();
const seen = new Map();
function classify(error, label, hasAnswer) {
  if (!error.message.startsWith('axe:')) throw error;
  const [header, ...groups] = error.message.split('\n- ');
  if (!groups.length) throw error;
  for (const group of groups) {
    const [rule, ...lines] = group.split('\n');
    const id = rule.split(' ')[0];
    const targets = lines.map(line => line.split(' :: ')[0].trim());
    if (hasAnswer && known.has(id) && targets.length === 2 && targets.every(target => known.get(id).test(target))) {
      seen.set(id, (seen.get(id) ?? 0) + 1);
      console.log('known', label, id);
    } else issues.push(header + '\n- ' + group);
  }
}

function geometry() {
  const log = document.querySelector('[data-conversation-check] [role=log]') ?? document.querySelector('[data-conversation-check]');
  const problems = new Set();
  const bounds = log.getBoundingClientRect();
  if (log.scrollWidth > log.clientWidth + 2) problems.add('log scrolls horizontally');
  for (const el of log.querySelectorAll('*')) {
    if (!el.clientWidth || el.closest('.sr-only')) continue;
    const rect = el.getBoundingClientRect();
    if (rect.left >= bounds.left - 1 && rect.right <= bounds.right + 1) continue;
    let parent = el.parentElement;
    while (parent && parent !== log && !/auto|scroll/.test(getComputedStyle(parent).overflowX)) parent = parent.parentElement;
    if (parent === log) problems.add('overflow ' + el.tagName + '.' + el.classList[0]);
  }
  for (const anim of document.getAnimations()) {
    const el = anim.effect?.target;
    if (el?.closest('[data-conversation-check], .phone-asks, .phone-dock') && anim.playState === 'running' && anim.effect.getTiming().iterations === Infinity)
      problems.add('motion ' + el.tagName + ' ' + anim.animationName);
  }
  return [...problems];
}

async function walk(page, log) {
  await log.focus();
  const before = await page.locator('form:has(textarea)').first().evaluateAll(els => els.length ? getComputedStyle(els[0]).borderColor : null);
  let visited = 0;
  for (let i = 0; i < 8; i++) {
    await page.keyboard.press(tabKey());
    const status = await page.evaluate(async before => {
      // WebKit can move the newly focused control into view at the end of
      // the first frame. Measure the painted result of Tab, as for theme changes.
      await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
      const el = document.activeElement;
      if (!el.closest('[data-conversation-check], .phone-asks, .phone-dock')) return 'end';
      const box = el.getBoundingClientRect();
      const hits = [0.15, 0.5, 0.85].map(x => document.elementFromPoint(box.x + box.width * x, box.y + box.height / 2));
      const visible = hits.map(node => el.contains(node));
      const style = getComputedStyle(el);
      const ring = el.matches('textarea') && getComputedStyle(el.form).borderColor !== before || parseFloat(style.outlineWidth) > 0 && style.outlineStyle !== 'none' || style.boxShadow !== 'none';
      if (document.querySelectorAll(':focus-visible').length !== 1 || !el.matches(':focus-visible') || !visible.some(Boolean)
        || !el.checkVisibility({ opacityProperty: true, visibilityProperty: true }) || !ring)
        return 'focus ' + JSON.stringify({ ring, visible, coveredBy: hits.map(node => node?.classList[0]) }) + ' ' + el.tagName + ' ' + (el.getAttribute('aria-label') || el.classList[0]);
      if (!visible[1]) return 'partial ' + visible.join('/') + ' ' + hits[1]?.classList[0];
      return 'ok';
    }, before);
    if (status === 'end') break;
    if (status.startsWith('partial ')) console.log(status);
    else if (status !== 'ok') return status;
    visited++;
  }
  return visited ? null : 'no Tab stop';
}

if (process.env.PERF_HEADED === '1' || process.env.AGORA_REMOTE_ORIGIN) throw new Error('Local headless harness only');
process.env.AGORA_E2E_AXE = '1';
const stack = await startStack();
const issues = [];
try {
  const { page, run, home, proj, bin, errors } = stack;
  page.setDefaultTimeout(8000);
  const fake = join(dirname(bin), process.platform === 'win32' ? 'agora-fake-agent.exe' : 'agora-fake-agent');
  const wrapper = join(home, 'conversation.cjs');
  writeFileSync(wrapper, '(' + fixture.toString() + ')()');
  writeFileSync(join(home, 'manifests', 'sample.toml'), 'kind = "sample"\ndisplay_name = "Sample"\nversion = "1"\nmin_engine = 47\n[structured]\nacp = { argv = ' +
    JSON.stringify([process.execPath, wrapper, fake]) + ' }\n');
  const log = page.locator('[role=log]').first();
  const box = page.locator('form textarea').first();
  const send = async text => {
    await box.fill(text);
    await page.locator('form [data-send]').click();
  };
  for (const lang of ['en', 'tr']) for (const width of [1440, 'pane', 390]) {
    const id = run(['agent', 'start', 'sample', '--cwd', proj]).match(/agent-\d+/)?.[0];
    assert.ok(id);
    await page.emulateMedia({ reducedMotion: 'reduce' });
    await openConversation(stack, id, lang, width);
    const check = async state => {
      const closed = state === 'ended' && !await log.count();
      const entry = closed ? page.getByRole('heading', { level: 2, name: /sample/i }).first() : log;
      await entry.evaluate((el, closed) => {
        const root = closed ? el.parentElement.parentElement.parentElement.parentElement : el.parentElement.parentElement;
        root.setAttribute('data-conversation-check', '');
        if (closed) el.tabIndex = -1;
      }, closed);
      const include = '[data-conversation-check], .phone-asks, .phone-dock';
      for (const colorScheme of ['light', 'dark']) {
        const label = [lang, width, state, colorScheme].join(' ');
        console.log(label);
        await page.emulateMedia({ colorScheme, reducedMotion: 'reduce' });
        await page.waitForFunction(t => document.documentElement.dataset.theme === t, colorScheme);
        if (!closed) await log.evaluate(el => { el.scrollTop = 0; });
        await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
        try { await checkA11y(page, { include, label }); }
        catch (e) { classify(e, label, state !== 'empty' && !closed); }
        for (const problem of await page.evaluate(geometry)) issues.push(label + ' ' + problem);
        const focus = await walk(page, entry);
        if (focus) issues.push(label + ' ' + focus);
      }
    };
    await log.locator('[data-chat-empty]').waitFor();
    await check('empty');
    await send('plan');
    for (const sel of ['table', 'blockquote', 'li', 'pre', '[data-status=failed]', '[data-diff-path]'])
      await log.locator(sel).first().waitFor({ state: 'attached' });
    assert.ok((await log.locator('[data-diff-path]').first().getAttribute('data-diff-path')).length > 180);
    // An opened one leaves the list, so always the first that is still closed.
    for (const closed of ['[data-steps]:not([open]) > summary', 'details:not([open])[data-status=failed] > summary, details:not([open])[data-diff-path] > summary'])
      for (let left = 20; await log.locator(closed).count(); left--) { assert.ok(left, 'does not open: ' + closed); await log.locator(closed).first().click(); }
    await log.locator('[data-status=failed]').first().waitFor();
    await log.locator('[data-diff-path][open]').first().waitFor();
    assert.ok(await log.evaluate(el => el.scrollHeight > el.clientHeight), 'long log');
    assert.ok(await log.locator('pre').evaluateAll(nodes => nodes.some(el => el.textContent.length > 350)), 'long code');
    await check('formatted-diff-failed');
    await send('ask');
    await page.locator(width === 390 ? '.phone-dock' : '[data-pinned-approvals]').waitFor();
    if (width === 390) await page.locator('.phone-dock').getByRole('button', { name: lang === 'en' ? 'Review and decide' : 'İncele ve karar ver', exact: true }).click();
    const request = page.locator(width === 390 ? '.phone-asks' : '[data-pinned-approvals]');
    const deny = request.getByRole('button', { name: lang === 'en' ? 'Deny' : 'Reddet', exact: true });
    await deny.waitFor();
    await check('permission');
    // WebKit can tab out to browser chrome. Returning to the page restarts the
    // decision dwell (T44). Focus via non-action text, then let click wait for
    // Deny to be enabled. Only one press may answer the request.
    if (!await page.evaluate(() => document.hasFocus())) {
      await request.locator('.approval-req__ask').click();
      await page.waitForFunction(() => document.hasFocus());
    }
    await pressAnswer(deny);
    await page.locator('[data-permission=denied]').waitFor();
    const stop = page.locator('[data-stop-turn]');
    await stop.waitFor({ state: 'hidden' });
    await send('slow');
    await stop.waitFor();
    await log.locator('[data-steps]').last().waitFor();
    await check('running');
    await send('queued');
    await page.locator('[data-queue]').waitFor();
    await check('queued');
    assert.ok(await page.locator('[data-queue]').isVisible(), 'still queued');
    run(['agent', 'stop', id]);
    await box.waitFor({ state: 'hidden' });
    await log.locator('table').or(page.getByRole('heading', { level: 2, name: /sample/i })).first().waitFor();
    await check('ended');
  }
  for (const id of known.keys()) {
    if (!seen.has(id)) issues.push('Fixed: remove ' + id + ' from the known list');
    else console.log('known total', id, seen.get(id));
  }
  assert.deepEqual(errors, []);
} finally {
  console.log('conversation findings', issues.length);
  for (const issue of issues) console.log(issue);
  await stack.close();
}
assert.equal(issues.length, 0);
