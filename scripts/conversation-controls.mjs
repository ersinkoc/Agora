// t-16188. Report only. Same prerequisites as browser-harness.mjs (Chromium, local stack).
// node scripts/conversation-controls.mjs capture before.json
// node scripts/conversation-controls.mjs compare before.json after.json [moves.json]
// moves.json: [{ "from": "Previous accessible name", "to": "New accessible name", "via": ["More"] }]
// Optional layout, width and state restrict a rule. No rule excuses a missing destination.
import { readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { root, startStack } from './browser-harness.mjs';

const read = path => JSON.parse(readFileSync(path, 'utf8'));
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
const widgets = 'button, a[href], input, textarea, select, summary, [tabindex], [contenteditable=true], [role=button], [role=switch], [role=checkbox], [role^=menuitem], [role=option], [role=meter]';
const popup = '[role=menu]:visible, [role=listbox]:visible, [role=dialog]:visible, [data-radix-popper-content-wrapper]:visible';

// Use the browser's accessibility tree, including names from labels, descendants and aria-labelledby.
// Tab numbers are pane-relative sequential focus order. Disabled controls and arrow-only choices have no stop.
async function inventory(scope, cdp, via, tries = 20) {
  const elements = scope.locator(widgets).filter({ visible: true });
  const rows = await elements.evaluateAll((nodes, selector) => {
    const order = window.__controlsOrder = [...document.querySelectorAll(selector)];
    return nodes.map(el => ({
      position: order.indexOf(el),
      index: el.tabIndex, disabled: el.matches(':disabled'), inert: !!el.closest('[inert]'),
      hook: el.getAttributeNames().find(k => k.startsWith('data-') && !['data-index', 'data-state'].includes(k)),
      menu: el.getAttribute('aria-haspopup') === 'menu',
    }));
  }, widgets);
  const { root } = await cdp.send('DOM.getDocument', { depth: -1 });
  const ids = new Map();
  function collect(node) {
    ids.set(node.nodeId, node.backendNodeId);
    node.children?.forEach(collect);
  }
  collect(root);
  const { nodeIds } = await cdp.send('DOM.querySelectorAll', { nodeId: root.nodeId, selector: widgets });
  const { nodes } = await cdp.send('Accessibility.getFullAXTree');
  // The page and its tree are read one after the other and matched by position: a control that came or went in between would give each row
  // after it the marks of its neighbour (a plain row taken for a submenu was pressed, t-19409). Then both are read again.
  // One that came and went leaves the two readings of the page equal; the tree's own count tells of it.
  const held = await scope.page().evaluate(([selector, count]) => {
    const now = [...document.querySelectorAll(selector)], then = window.__controlsOrder;
    return count === then.length && now.length === then.length && now.every((el, i) => el === then[i]);
  }, [widgets, nodeIds.length]);
  if (!held) {
    if (tries <= 1) throw Error('The controls never held still');
    await scope.page().waitForTimeout(100);
    return inventory(scope, cdp, via, tries - 1);
  }
  const tree = new Map(nodes.filter(n => !n.ignored).map(n => [n.backendDOMNodeId, n]));
  const controls = [];
  for (const row of rows) {
    if (row.inert) continue;

    const ax = tree.get(ids.get(nodeIds[row.position]));
    if (!ax || row.index < 0 && ['generic', 'none', 'status', 'group'].includes(ax.role.value)) continue;
    const name = ax.name?.value ?? '';
    const enabled = !row.disabled && !ax.properties?.some(p => p.name === 'disabled' && p.value.value);
    const trigger = enabled && (row.menu || ax.role.value === 'button' && /^(More|\+|Context(?: usage)?(?:,|:|$))/i.test(name));
    controls.push({ role: ax.role.value, name, enabled, tab: null, via, presses: via.length + 1,
      hook: row.hook, index: row.disabled ? -1 : row.index, trigger });
  }

  controls.filter(c => c.index >= 0).sort((a, b) => (a.index || Infinity) - (b.index || Infinity))
    .forEach((c, i) => { c.tab = i + 1; });
  return controls;
}

async function snapshot(page, cdp, pane, path = []) {
  const all = [];
  async function visit(scope, via) {
    const controls = await inventory(scope, cdp, via);
    for (const { trigger, index, ...row } of controls) {
      all.push(row);
      if (!trigger || via.includes(row.name)) continue;
      // Controls such as "Jump to latest" can come and go while another menu closes.
      await scope.getByRole(row.role, { name: row.name, exact: true }).click();
      const menu = page.locator(popup).last();
      await menu.waitFor();
      await visit(menu, [...via, row.name]);
      await page.keyboard.press(via.length ? 'ArrowLeft' : 'Escape');
      if (!via.length) await menu.waitFor({ state: 'hidden' });
    }
  }
  await visit(pane, path);
  return all;
}

async function capture(split) {
  if (process.env.AGORA_REMOTE_ORIGIN || process.env.E2E_ENGINE === 'webkit') throw Error('Use local Chromium');
  const bin = process.env.AGORA_TEST_BINARY ?? process.env.AGORA_PERF_BIN ?? join(root, 'target/debug/agora');
  const fake = join(dirname(bin), process.platform === 'win32' ? 'agora-fake-agent.exe' : 'agora-fake-agent');
  const argv = JSON.stringify([fake, '--acp', '--config-options']);
  const stack = await startStack({ manifests: {
    'controls.toml': `kind = "controls"
display_name = "Controls"
version = "1"
min_engine = 47
[structured]
acp = { argv = ${argv} }
[paste]
image = "acp"
`,
  } });
  const { page, run, origin, proj } = stack;
  const cases = [];
  try {
    page.setDefaultTimeout(10000);
    const cdp = await page.context().newCDPSession(page);
    const pane = page.locator(split ? '[data-pane=p0]' : '.phone__top:visible, .phone__main:visible, .phone-dock:visible, .ide:has(.pane[role=group]):visible');
    const log = pane.locator('[role=log]');
    const send = async text => {
      await pane.locator('form textarea').fill(text);
      await pane.locator('[data-send]').click();
    };
    const record = async state => {
      for (const width of split ? [1440] : [1440, 476, 390]) {
        await page.setViewportSize({ width, height: width === 390 ? 844 : 900 });
        if (state === 'ended') await pane.locator('[data-ended-actions], h2').first().waitFor();
        else {
          await pane.locator('form textarea').waitFor();
          if (state === 'waiting') {
            await pane.locator('[data-pinned-approvals], .phone-dock__head, [id^=phone-ask-]').first().waitFor();
            // Sample after the 600 ms answer guard on a layout change. Never answer the request.
            await page.waitForTimeout(900);
          }
          if (state === 'queued') await pane.locator('[data-queue]').waitFor();
          if (state === 'running') await pane.locator('[data-stop-turn]').waitFor();
          if (state === 'long') await log.getByText('counted', { exact: true }).first().waitFor();
        }
        // Let the new layout, its observers and the scroll to the latest message settle.
        await page.waitForTimeout(250);
        if (state === 'long') {
          // A short group may start open. Compare the same two views regardless of its default.
          const group = log.locator('details[data-steps][open] > summary').first();
          if (await group.isVisible()) await group.click();
          await log.evaluate(el => { el.scrollTop = el.scrollHeight; });
          await page.waitForTimeout(150);
        }
        const controls = await snapshot(page, cdp, pane);
        if (state === 'empty') {
          const field = pane.locator('form textarea');
          await field.fill('/');
          const list = pane.locator('[role=listbox]');
          await list.waitFor();
          controls.push(...await snapshot(page, cdp, list, ['/']));
          await page.keyboard.press('Escape');
          await field.fill('');
        }
        const layout = split ? 'pane' : 'window';
        const paneWidth = split ? Math.round((await pane.boundingBox()).width) : width;
        if (split && Math.abs(paneWidth - 476) > 12) throw Error('Expected a narrow agent pane, got ' + paneWidth);
        console.error(layout, paneWidth, state, controls.length);
        cases.push({ layout, width, paneWidth, state, controls });
        if (state === 'long') {
          // Open the thought, the group and the individual call, including any controls inside its output.
          const opened = [];
          for (const selector of ['[data-thought]', '[data-steps]', '[data-steps] details']) {
            const summary = log.locator(selector + ':not([open]) > summary').first();
            if (await summary.isVisible()) {
              const handle = await summary.elementHandle();
              await handle.click();
              opened.unshift(handle);
            }
          }
          await log.locator('[data-thought]').first().waitFor();
          cases.push({ layout, width, paneWidth, state: 'long-open', controls: await snapshot(page, cdp, pane) });
          for (const summary of opened) await summary.click();
          await log.evaluate(el => { el.scrollTop = el.scrollHeight; });
        }
      }
    };
    const start = async () => {
      const id = run(['agent', 'start', 'controls', '--cwd', proj]).match(/agent-\d+/)?.[0];
      if (!id) throw Error('No fake agent');
      if (split) {
        // Written as the next page starts, as in e2e-pane-composer: the page open now fills its empty pane with this agent and saves that,
        // which can come after a write made from here and leave no pane p0. Keep the second pane out of the inventory.
        await page.addInitScript(agent => {
          const children = [{ type: 'pane', id: 'p0', panel: 'agent', bind: { agent } }, { type: 'pane', id: 'p1', panel: 'empty' }];
          const root = { type: 'split', direction: 'row', ratios: [0.654, 0.346], children };
          localStorage.setItem('agora.workspace.v1', JSON.stringify({ version: 1, layout: { version: 1, root }, focus: 'p0', touched: true }));
          localStorage.setItem('agora.shell.place', 'agents');
          localStorage.setItem('agora.attention.mode', 'off');
        }, 'laptop/' + id);
        await page.goto(origin + '/?inventory=' + id + '#/agents');
      } else await page.goto(origin + '/#/agent/' + encodeURIComponent('laptop/' + id));
      await pane.locator('form button[aria-haspopup=menu]').first().waitFor({ timeout: 30000 });
      return id;
    };
    const id = await start();
    await record('empty');
    await send('rich');
    await log.getByText('done', { exact: true }).first().waitFor();
    await send('A long example line for scrolling.\n'.repeat(55));
    await log.locator('[data-role=agent]').filter({ hasText: 'A long example' }).first().waitFor();
    await send('usage');
    await log.getByText('counted', { exact: true }).first().waitFor();
    // Reopen the completed transcript so its transient plan strip does not depend on resize timing.
    await pane.locator('[data-stop-turn]').waitFor({ state: 'hidden' });
    await page.reload();
    await record('long');
    await send('slow');
    await pane.locator('[data-stop-turn]').waitFor();
    await record('running');
    await send('later');
    await record('queued');
    await pane.locator('[data-stop-turn]').click();
    await log.locator('[data-role=agent]').filter({ hasText: 'later' }).first().waitFor();
    run(['agent', 'stop', id]);
    await pane.locator('form textarea').waitFor({ state: 'hidden' });
    await record('ended');
    await start();
    await send('ask');
    await record('waiting');
    if (stack.errors.length) throw Error(stack.errors.join('\n'));
    return cases;
  } finally {
    await stack.close();
  }
}

// Match a multiset, preserving repeated names (e.g. Copy). First reserve unchanged controls,
// then moves, then explicit renames or a unique stable hook. Never infer a rename by position.
// The fake's tool duration varies across runs. Keep the original accessible name in the inventory.
const label = c => c.name.replace(/^Read a\.rs [\d.]+ s Done$/, 'Read a.rs Done');
function compare(before, after, moves) {
  const report = [];
  for (const { layout, width, state, controls } of before) {
    const current = after.find(c => c.layout === layout && c.width === width && c.state === state);
    if (!current) throw Error('Missing capture: ' + width + ' ' + state);
    const left = new Set(controls);
    const right = new Set(current.controls);
    const rules = moves.filter(m => (!m.layout || m.layout === layout) && (!m.width || m.width === width) && (!m.state || m.state === state));
    const rule = (a, b) => rules.some(m => m.from === a.name && m.to === b.name && (!m.via || same(m.via, b.via)));
    const add = (change, from, to) => report.push({ layout, width, state, change, from, to,
      ...(from && to ? { accepted: rule(from, to), extraPresses: to.presses - from.presses } : {}) });
    const pass = match => {
      for (const a of left) {
        const b = [...right].find(b => match(a, b));
        if (!b) continue;
        left.delete(a);
        right.delete(b);
        const changes = [];
        if (label(a) !== label(b)) changes.push('renamed');
        if (!same(a.via, b.via)) changes.push(b.via.length > a.via.length ? 'moved into menu' : 'moved');
        if (a.enabled !== b.enabled) changes.push('enabled');
        if (a.role !== b.role) changes.push('role');
        if (a.tab !== b.tab) changes.push('tab');
        if (changes.length) add(changes, a, b);
      }
    };
    pass((a, b) => label(a) === label(b) && a.role === b.role && same(a.via, b.via));
    pass(rule);
    pass((a, b) => a.name && label(a) === label(b));
    pass((a, b) => a.hook && a.hook === b.hook && controls.filter(c => c.hook === a.hook).length === 1
      && current.controls.filter(c => c.hook === b.hook).length === 1);
    for (const a of left) add(['gone'], a);
    for (const b of right) add(['new'], undefined, b);
  }
  return { missing: report.filter(r => r.change.includes('gone')).map(({ layout, width, state, from }) => ({ layout, width, state, ...from })), report };
}

const [command, file, after, moves] = process.argv.slice(2);
if (command === 'capture' && file) writeFileSync(file, JSON.stringify([...await capture(true), ...await capture(false)], null, 2) + '\n');
else if (command === 'compare' && file && after) console.log(JSON.stringify(compare(read(file), read(after), moves ? read(moves) : []), null, 2));
else throw Error('Use capture file.json or compare before.json after.json [moves.json]');
