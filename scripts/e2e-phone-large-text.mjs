// With larger text every text grows, and nothing is cut off at the edge (t-18037, t-18441, t-18473). The size is the browser's own letter
// size, as a person sets it (WebKit has no switch for it: there the page's scale stands in, which comes to the same). The demo window, in
// Turkish (the longer words): on a touch screen 320 and 390 px wide at 200 %, and on a desktop 1440 px wide at 150 %. Page by page: Home,
// Agents, Projects, a project's tabs, Team chat, Machines, a machine's pages, an agent, its conversation with a group of steps opened and
// a step that runs, More, Settings and its sections. Then, on the phone at Agora's own largest text size (150 %), an agent's pages and the
// windows and requests of PLACES; and at both sizes of the phone the windows of OPENED (t-18559). On each page it lists
//   1. every text, picture and control that ends beyond the page's edge, or beyond a box that cuts what does not fit;
//   2. every button whose words stand outside it,
//      or stand higher than the pill drawn behind them (t-18505);
//   3. every control that lies over another one of the same layer;
//   4. every picture, mark or count that wrapping has left alone on a line, away from the words it belongs to;
//   5. every word of at most eight letters that is broken in two (t-18401, t-18441): it needs the line, and what stands beside it the next;
//   6. every text whose size does not follow the page's (t-18441), however well it fits;
//   7. every portrait, picture or control whose top or bottom its card cuts off, and every picture that stands outside its card;
//   8. every choice of a row (a colour's dot) drawn larger than its own button, so that it lies over the next one;
//   9. every name an ellipsis leaves less than two letters' room, and every word of the page's head above the screen;
//  10. every way to sign in whose name is cut (t-18559).
// What stands in a strip or a table a finger scrolls sideways is no fault, and neither is a line that ends in an ellipsis on purpose.
//
//   cd apps/web && npm ci && npm run gen
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/e2e-phone-large-text.mjs
//   AGORA_SCREENSHOTS=<dir> … also writes large-text-<page>-<width>-<theme>.png; LARGE_TEXT_ONLY=machines,home walks only those pages.
import { createRequire } from 'node:module';
import { mkdirSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { engine, launch } from './e2e-engine.mjs';
import { createServer } from './vite-server.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
const pw = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
const shots = process.env.AGORA_SCREENSHOTS ? resolve(root, process.env.AGORA_SCREENSHOTS) : '';
if (shots) mkdirSync(shots, { recursive: true });
const only = process.env.LARGE_TEXT_ONLY?.split(',');
// 1 walks with the usual text size, to hold two versions' pictures side by side: what is mended for large text changes nothing there.
// 0 walks the phone's pages as a narrow window with a mouse, where nothing is grown for a finger. LARGE_TEXT_WINDOW=phone or desk walks one.
const WINDOWS = [
  { name: 'phone', scale: '2', touch: process.env.LARGE_TEXT_TOUCH !== '0', height: 844, widths: [320, 390], ready: '.phone__bottom' },
  { name: 'desk', scale: '1.5', touch: false, height: 900, widths: [1440], ready: 'footer' },
  // Agora's own text size, which goes to 24 px: `rem` in a media query stays the browser's, so what asks one there does not follow (t-18559).
  { name: 'own', scale: '1.5', own: true, touch: process.env.LARGE_TEXT_TOUCH !== '0', height: 844, widths: [320, 390], ready: '.phone__bottom' },
].filter(({ name }) => (process.env.LARGE_TEXT_WINDOW ?? name) === name).map((w) => ({ ...w, scale: process.env.LARGE_TEXT_SCALE ?? w.scale }));

const PAGES = Object.entries({
  home: '#/', needs: '#/needs', agents: '#/agents', agent: '#/agent/a1', 'agent-asks': '#/agent/a2',
  projects: '#/projects', 'project-overview': '#/projects/demo-login', 'project-tasks': '#/projects/demo-login/tasks', 'project-doing': '#/projects/demo-login/tasks',
  'project-changes': '#/projects/demo-login/changes', 'project-settings': '#/projects/demo-login/settings', flow: '#/board/flow',
  'agent-steps': '#/agent/a9', chat: '#/messages', 'chat-all': '#/messages/all',
  machines: '#/machines', machine: '#/machines/laptop', 'machine-updates': '#/machines/laptop/updates',
  'machine-permissions': '#/machines/laptop/permissions', 'machine-settings': '#/machines/laptop/settings',
  more: '#/more', changes: '#/changes', usage: '#/usage', clipboard: '#/clipboard',
  settings: '#/settings',
  ...Object.fromEntries(['appearance', 'notifications', 'terminal', 'keyboard', 'sign-in', 'devices', 'agents', 'helpers', 'shared', 'plugins',
    'audit', 'about', 'advanced'].map((id) => [`settings-${id}`, `#/settings/${id}`])),
}).filter(([name]) => !only || only.includes(name));

// The gallery is long, and a part that lands above a button moves it between the press and its release: the press is lost (WebKit, seldom).
// So the button is brought into sight first and pressed once it has stood still for a second; a press that opens nothing all the same
// is red and says where it fell.
const pressStill = async (page, button, opens) => {
  const at = page.locator(button).first();
  await at.scrollIntoViewIfNeeded();
  await at.evaluate((el) => new Promise((done) => { let last, since = performance.now(); const began = since;
    const look = () => { const b = el.getBoundingClientRect(), now = `${b.x}/${b.y}/${b.width}/${b.height}`, t = performance.now(); if (now !== last) { last = now; since = t; } if (t - since > 1000 || t - began > 30_000) done(); else requestAnimationFrame(look); }; look(); }));
  await page.evaluate(() => { const fell = window.__fell = []; for (const kind of ['pointerdown', 'pointerup', 'click']) window.addEventListener(kind, (e) => fell.push(`${kind} on ${e.target.tagName.toLowerCase()} "${e.target.textContent.trim().slice(0, 30)}"`), { capture: true, once: true }); });
  await at.click();
  if (!await page.locator(opens).first().waitFor({ timeout: 30_000 }).then(() => true, () => false)) throw new Error(`the press on ${button} opened nothing: ${(await page.evaluate(() => window.__fell)).join(', ')}`);
};

// Windows and requests, walked at Agora's own text size: where the sample stands, what opens it, and the part that is read alone.
const flowSetup = async (page) => {
  await page.locator('[data-phone-tab=projects]').click();
  await page.locator('[data-phone-board] [data-project-view=flow]').click();
  await page.locator('[data-phone-flow] [data-flow-change] button').click();
};
const PLACES = Object.entries({
  'flow-setup': { url: '?demo-flow=phone#/demo', open: flowSetup, part: '[data-flow-setup]' },
  'flow-setup-end': { url: '?demo-flow=phone#/demo', open: flowSetup, part: '[data-flow-setup]', end: true },
  'start-grant': { url: '#/gallery', open: (page) => pressStill(page, '[data-start-grant-gallery] .kit-btn', '[data-start-grant-dialog]'), part: '[data-start-grant-dialog]' },
  'sign-in': { url: '#/gallery', part: '[data-sign-in]' },
}).filter(([name]) => !only || only.includes(name));
// The windows a press opens on the pages above, at both large sizes of a phone: the page, what to press there one after the other, the window.
const pressed = (page, ...names) => async (window) => {
  await window.evaluate((to) => { location.hash = to; }, page);
  await window.waitForLoadState('networkidle');
  await window.waitForTimeout(350);
  for (const name of names) await window.getByRole('button', { name, exact: true }).or(window.getByRole('menuitem', { name, exact: true })).filter({ visible: true }).first().click();
};
const OPENED = Object.entries({
  'window-search': { open: pressed('#/', 'Ara'), part: '.palette' },
  'window-start': { open: pressed('#/agents', 'Ajan başlat'), part: '.start-window' },
  'window-changes': { open: pressed('#/agent/a1', '4 dosya değişti'), part: '[role="dialog"].inset-2' },
  'window-about': { open: pressed('#/agent/a1', 'claude · amber için işlemler', 'Bu ajan hakkında'), part: ':is([data-agent-about], .tip-bubble)' },
  'window-last-reply': { open: pressed('#/agent/a1', 'claude · amber için işlemler', 'Son yanıtı kopyala'), part: '[data-last-reply]' },
  'window-agent-tasks': { open: pressed('#/agent/a1', 'Görevler, 2 açık'), part: '[data-agent-tasks-dialog]' },
  'window-limits': { open: pressed('#/agent/a2', /^Plan limitleri · Bağlam/), part: '.reset-dialog' },
  'window-board-show': { open: pressed('#/projects/demo-login/tasks', 'Göster'), part: '[data-phone-board-sheet]' },
  'window-take-over': { open: pressed('#/machines/laptop/permissions', /devralabilsin/), part: '[data-take-over-confirm]' },
  'window-colour': { open: async (page) => { await pressed('#/machines/laptop/settings')(page); await page.locator('[data-colour="custom"]').click(); }, part: '[data-colour-dialog]' },
  'window-import-keys': { open: pressed('#/settings/keyboard', 'İçe aktar…'), part: '.keys-import' },
}).map(([name, place]) => [name, { url: '#/demo', ...place }]).filter(([name]) => !only || only.includes(name));
/** Runs in the page: only `part` stays, so what stands behind it is not read. A rule, for the gallery's late parts
 *  draw it anew; and the gallery shows each sample twice, dark and light: one is read. */
function alone([part, end]) {
  const rule = document.getElementById('walk-alone') ?? document.head.appendChild(Object.assign(document.createElement('style'), { id: 'walk-alone' }));
  rule.textContent = `body *:not(${part}, ${part} *, :has(${part})), .theme-panel ~ .theme-panel { display: none !important; }`;
  const it = document.querySelector(part);
  it.scrollIntoView({ block: 'start' });
  it.scrollTop = end ? it.scrollHeight : 0;
}

// What to press on a page before it is read: the agent's conversation, and every step in it opened.
const PRESS = {
  'project-doing': async (page) => {
    const doing = page.locator('[data-lane-tab="doing"]');
    if (await doing.isVisible()) await doing.click();
  },
  'agent-steps': async (page) => {
    await page.locator('[data-view="chat"]').press('Enter');
    await page.locator('[data-live-step]').waitFor();
    await page.evaluate(() => { for (const group of document.querySelectorAll('[role="log"] [data-steps]:not(:has([data-live-step]))')) group.open = true; });
    await page.locator('[role="log"]').evaluate((log) => { log.scrollTop = log.scrollHeight; });
  },
};
// The sample conversation ends well: it gets a turn with a failed step, a file written, reads folded into one, and a step that still runs.
const moreSteps = `
const sample = demoTerminalConversation;
export { withSteps as demoTerminalConversation };
function withSteps() {
  const lines = sample(); const at = lines.at(-1).atMs; let id = lines.at(-1).id;
  const step = (s, name, args, callKind, over) => ({ id: ++id, atMs: at + s * 1000, role: 'agent', kind: 'tool', text: tool(name, args), path: '', callId: 'more_' + id, callKind, status: 'completed', startedMs: at + s * 1000, ...over });
  return [...lines, { id: ++id, atMs: at + 1000, role: 'user', kind: 'text', text: 'And the sign-out?', path: '' },
    step(2, 'Read', { file_path: 'src/auth/session.rs' }, 'read', { endedMs: at + 2400 }), step(3, 'Read', { file_path: 'src/auth/sign_out.rs' }, 'read', { endedMs: at + 3400 }),
    step(4, 'Write', { file_path: 'tests/sign_out.rs', content: 'use auth;' }, 'edit', { endedMs: at + 4200 }),
    step(5, 'Bash', { command: 'cargo test -p auth sign_out' }, 'run', { status: 'failed', endedMs: at + 17000, output: 'test result: FAILED. 0 passed; 1 failed' }),
    { id: ++id, atMs: at + 18000, role: 'agent', kind: 'text', text: 'The test needs the pool too.', path: '' },
    step(19, 'Bash', { command: 'cargo test -p auth sign_out' }, 'run', { status: 'in_progress', output: '   Compiling auth v0.4.2' })];
}`;

/** Runs in the page: the faults of what is drawn now, each said once by the outermost element that has it. */
function faults({ route, touch }) {
  const width = document.documentElement.clientWidth;
  const say = (el) => {
    const words = (el.getAttribute('aria-label') || el.textContent || '').trim().replace(/\s+/g, ' ').slice(0, 40);
    const cls = typeof el.className === 'string' ? el.className.split(/\s+/).filter(Boolean).slice(0, 3).join('.') : '';
    return `${el.tagName.toLowerCase()}${cls ? `.${cls}` : ''} "${words}"`;
  };
  // Words for a screen reader only stand in a box of one pixel.
  const unseen = (el) => { const box = el.closest('.sr-only'); return !!box && getComputedStyle(box).position === 'absolute'; };
  const shown = (el, r) => r.width > 1 && r.height > 1 && !unseen(el) && el.checkVisibility({ opacityProperty: true, visibilityProperty: true });
  // What the box round an element does with its width: it scrolls, it cuts, or neither.
  const frameOf = (el, own = false) => {
    for (let box = own ? el : el.parentElement; box && box !== document.body; box = box.parentElement) {
      const style = getComputedStyle(box);
      if (/auto|scroll/.test(style.overflowX) && box.scrollWidth > box.clientWidth + 1) return { scrolls: box };
      if (/hidden|clip/.test(style.overflowX)) return { box, ellipsis: style.textOverflow === 'ellipsis' };
    }
    return {};
  };
  // A page's own scrolling box that grew wider than the page is the fault itself, not a strip: a strip is shorter than half the screen.
  // A conversation's log is a page's box however short it is on a small screen.
  const strip = (box) => !box.matches('[role="log"]') && (box.clientHeight < innerHeight / 2 || box.matches('pre, table, [role="table"], [data-board-lanes]') || box.querySelector(':scope > table'));
  const out = [];
  const beyond = (el, r, own = false) => {
    if (!shown(el, r)) return;
    const frame = frameOf(el, own);
    if (frame.box && frame.box.clientWidth <= 1) return; // words kept for a screen reader
    if (frame.ellipsis || (frame.scrolls && strip(frame.scrolls))) return;
    const edge = frame.box?.getBoundingClientRect();
    // A box that cuts, inside a strip: only its own edge counts, for the strip scrolls it into sight.
    const outer = frame.box && frameOf(frame.box).scrolls;
    const wide = outer && strip(outer) ? Infinity : width;
    const right = Math.min(wide, edge ? edge.right : wide);
    const left = Math.max(0, edge ? edge.left : 0);
    const over = Math.round(Math.max(r.right - right, left - r.left));
    if (over > 1) out.push({ el, over, by: frame.box && edge.right < width - 1 ? say(frame.box) : 'page' });
  };
  const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  while (walker.nextNode()) {
    const node = walker.currentNode;
    // The dot between two facts is cut on purpose where it would begin a line.
    if (!node.data.trim() || node.data.trim() === '·' || node.parentElement.closest('script, style, svg, .xterm, canvas')) continue;
    if (getComputedStyle(node.parentElement).textOverflow === 'ellipsis') continue;
    const range = document.createRange();
    range.selectNodeContents(node);
    const control = node.parentElement.closest('button, a.kit-btn, [role="tab"]');
    const box = control?.getBoundingClientRect();
    for (const r of range.getClientRects()) {
      beyond(node.parentElement, r, true);
      if (!box || !shown(node.parentElement, r)) continue;
      const over = Math.round(Math.max(r.right - box.right, box.left - r.left));
      if (over > 2 && !control.contains(frameOf(node.parentElement, true).box ?? null)) out.push({ el: control, over, by: 'its own button' });
    }
  }
  const wordRects = (el) => {
    const range = document.createRange();
    const texts = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
    const all = [];
    while (texts.nextNode()) if (texts.currentNode.data.trim()) { range.selectNodeContents(texts.currentNode); all.push(...range.getClientRects()); }
    return all;
  };
  const CONTROL = 'button, a[href], input, select, textarea, [role="button"], [role="switch"], [role="tab"]';
  const controls = [...document.querySelectorAll(CONTROL)].filter((el) => shown(el, el.getBoundingClientRect()));
  for (const el of [...controls, ...document.querySelectorAll('img, svg, meter, progress, [role="meter"], [role="progressbar"]')]) {
    beyond(el, el.getBoundingClientRect());
  }
  // A pill drawn behind a control's words (its ::before) grows with them, or they stand out of it above and below.
  const pills = [];
  for (const el of controls) {
    const pill = getComputedStyle(el, '::before');
    if (pill.content === 'none' || pill.position !== 'absolute' || (parseFloat(pill.borderTopWidth) === 0 && pill.backgroundColor === 'rgba(0, 0, 0, 0)')) continue;
    if (parseFloat(pill.width) < el.clientWidth - 4) continue; // a mark, not a ground
    const words = Math.max(0, ...wordRects(el).map((r) => r.height));
    if (words > parseFloat(pill.height) + 1) pills.push(`words ${Math.round(words)} px high on a pill of ${Math.round(parseFloat(pill.height))} px: ${say(el)}`);
  }
  // The part of an element a person can see: what no box round it cuts away (a list scrolled under the bar at the bottom is no overlap).
  const seenPart = (el, r = el.getBoundingClientRect()) => {
    let { left, right, top, bottom } = r;
    for (let box = el.parentElement; box && box !== document.body; box = box.parentElement) {
      const style = getComputedStyle(box);
      if (style.overflowX === 'visible' && style.overflowY === 'visible') continue;
      const b = box.getBoundingClientRect();
      left = Math.max(left, b.left); right = Math.min(right, b.right); top = Math.max(top, b.top); bottom = Math.min(bottom, b.bottom);
    }
    return { left, right, top, bottom };
  };
  const layerOf = (el) => {
    for (let box = el; box; box = box.parentElement) if (/fixed|sticky/.test(getComputedStyle(box).position)) return box;
    return null;
  };
  // A card that is a button has its own ⋯ standing in it on purpose: there only the card's words count.
  const wordsOf = (el) => {
    const range = document.createRange();
    const all = [];
    const texts = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
    while (texts.nextNode()) {
      const at = texts.currentNode;
      if (!at.data.trim() || !shown(at.parentElement, at.parentElement.getBoundingClientRect())) continue;
      range.selectNodeContents(at);
      const own = at.parentElement.getBoundingClientRect();
      const cuts = getComputedStyle(at.parentElement).overflowX !== 'visible';
      for (const r of range.getClientRects()) {
        const part = seenPart(at.parentElement, r);
        all.push(cuts ? { ...part, left: Math.max(part.left, own.left), right: Math.min(part.right, own.right) } : part);
      }
    }
    return all;
  };
  const parts = controls.map((el) => ({ el, box: seenPart(el), layer: layerOf(el) }));
  const meet = (p, q) => [Math.min(p.right, q.right) - Math.max(p.left, q.left), Math.min(p.bottom, q.bottom) - Math.max(p.top, q.top)];
  const overlaps = [];
  parts.forEach((a, i) => parts.slice(i + 1).forEach((b) => {
    if (a.el.contains(b.el) || b.el.contains(a.el) || a.layer !== b.layer) return;
    if (a.el.closest('.machine-list__faces') && b.el.closest('.machine-list__faces')) return; // portraits in a stack
    if (a.el.closest('label') && a.el.closest('label') === b.el.closest('label')) return;
    const [x, y] = meet(a.box, b.box);
    if (x <= 2 || y <= 2) return;
    // A finger-sized ⋯ may stand a little over its card's edge: its middle says whether it stands in the card.
    const inside = (p, q) => {
      const [mx, my] = [(q.left + q.right) / 2, (q.top + q.bottom) / 2];
      return q.right - q.left < (p.right - p.left) / 2 && mx > p.left && mx < p.right && my > p.top && my < p.bottom;
    };
    const [big, small] = inside(a.box, b.box) ? [a, b] : inside(b.box, a.box) ? [b, a] : [];
    if (big && !wordsOf(big.el).some((w) => { const [dx, dy] = meet(w, small.box); return dx > 2 && dy > 2; })) return;
    overlaps.push(`over ${say(a.el)} and ${say(b.el)} (${Math.round(x)} x ${Math.round(y)} px)`);
  }));
  // An arrow under its row's name, a count under its room, a portrait over its agent's name: nothing is cut, and still it reads wrong. A percentage says what it is.
  const alone = [];
  const mark = (el) => !el.matches(CONTROL) && !el.querySelector(CONTROL) && /^[\d\s.,+]*$/.test([...el.querySelectorAll('.sr-only')].reduce((words, hidden) => words.replace(hidden.textContent, ''), el.textContent));
  for (const row of document.querySelectorAll('body *')) {
    const style = getComputedStyle(row);
    if (style.display !== 'flex' || style.flexWrap === 'nowrap' || style.flexDirection !== 'row') continue;
    const kids = [...row.children].map((el) => ({ el, r: el.getBoundingClientRect() })).filter(({ el, r }) => shown(el, r) && !/absolute|fixed/.test(getComputedStyle(el).position));
    if (kids.length < 2 || kids.every(({ el }) => mark(el))) continue;
    for (const { el, r } of kids) if (mark(el) && !kids.some((k) => k.el !== el && k.r.top < r.bottom - 1 && k.r.bottom > r.top + 1)) alone.push(`alone on a line of ${say(row)}: ${say(el)}`);
  }
  // Half the page's scale halves every text: one that stays has a size of its own in px, and does not grow with the browser's either.
  // The terminal has the person's own size, and a key of its bar holds no more than its 44 px. The five names of the bottom bar stop growing
  // where a larger one would be cut (t-19369): that they are whole is checked below.
  const texts = [];
  const all = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  while (all.nextNode()) {
    const el = all.currentNode.parentElement;
    if (all.currentNode.data.trim() && !el.closest('script, style, .xterm, .key-bar, [data-phone-tab]') && shown(el, el.getBoundingClientRect())) texts.push([el, parseFloat(getComputedStyle(el).fontSize)]);
  }
  const page = document.documentElement.style;
  const own = [page.getPropertyValue('--text-scale'), page.getPropertyPriority('--text-scale')];
  page.setProperty('--text-scale', String(parseFloat(getComputedStyle(document.documentElement).getPropertyValue('--text-scale')) / 2), 'important');
  const still = texts.filter(([el, was]) => parseFloat(getComputedStyle(el).fontSize) > was * 0.75).map(([el, was]) => `does not grow, ${was} px: ${say(el)}`);
  page.setProperty('--text-scale', ...own);
  const broken = [];
  for (const name of new Set(texts.map(([el]) => el))) {
    // A request's words and where they stand are the maintainer's to change (docs/backlog/follow-ups.md).
    if (name.closest('pre, code, .phone-req')) continue;
    const texts = document.createTreeWalker(name, NodeFilter.SHOW_TEXT);
    while (texts.nextNode()) if (texts.currentNode.parentElement === name) for (const word of texts.currentNode.data.matchAll(/[^\s-]{2,8}(?!\S)/g)) {
      if (word.index && /\S/.test(texts.currentNode.data[word.index - 1])) continue; // the end of a longer word
      const range = document.createRange();
      range.setStart(texts.currentNode, word.index);
      range.setEnd(texts.currentNode, word.index + word[0].length);
      if (shown(name, name.getBoundingClientRect()) && new Set([...range.getClientRects()].map((r) => Math.round(r.top))).size > 1) broken.push(`the word "${word[0]}" is broken in ${say(name)}`);
    }
  }
  const more = [];
  const PICTURE = 'img, svg, .state-ring, .kit-avatar';
  for (const el of [...controls, ...document.querySelectorAll(PICTURE)]) {
    const r = el.getBoundingClientRect();
    if (!shown(el, r) || el.parentElement.closest(PICTURE)) continue;
    for (let box = el.parentElement; box && box !== document.body; box = box.parentElement) {
      const style = getComputedStyle(box);
      if (/auto|scroll/.test(style.overflowY)) break; // a finger brings the rest
      if (!/hidden|clip/.test(style.overflowY)) continue;
      const b = box.getBoundingClientRect();
      const over = Math.round(Math.max(b.top - r.top, r.bottom - b.bottom));
      if (b.width > 1 && over > 1 && box.closest('li, button, .kit-card')) more.push(`cut ${over} px in height by ${say(box)}: ${say(el)}`);
      break;
    }
    const card = !el.matches(CONTROL) && el.closest('.kit-card')?.getBoundingClientRect();
    const out = card ? Math.round(Math.max(r.right - card.right, card.left - r.left)) : 0;
    if (out > 1 && !/auto|scroll/.test(getComputedStyle(el.closest('.kit-card')).overflowX)) more.push(`${out} px outside its card: ${say(el.closest(CONTROL) ?? el)}`);
  }
  for (const choice of document.querySelectorAll('[role="radio"]')) {
    const box = choice.getBoundingClientRect();
    for (const dot of choice.children) {
      if (getComputedStyle(dot).position === 'absolute') continue; // a tick on the corner stands out on purpose
      const r = dot.getBoundingClientRect();
      if (shown(dot, r) && Math.max(r.right - box.right, box.left - r.left, r.bottom - box.bottom, box.top - r.top) > 2) more.push(`larger than its button: ${say(choice)}`);
    }
  }
  for (const el of document.querySelectorAll('h1, b, .pane-name, .pane-name__last, [data-pane-who-name], .phone-row__name, .kit-row__label, [data-agent-title]')) {
    const style = getComputedStyle(el);
    if (style.textOverflow !== 'ellipsis' || !shown(el, el.getBoundingClientRect()) || el.scrollWidth <= el.clientWidth + 1) continue;
    // An agent's own name of two halves shows the half that tells it apart first ("teal" of "codex · teal"): with that half whole and in
    // sight, the name is read. Only a name that says so (AgentHeadingName): a pane's label or a title may end in " · X" too.
    const last = el.querySelector(':scope > [data-agent-name-last]');
    if (last?.textContent.trim()) {
      const r = last.getBoundingClientRect();
      const p = seenPart(last, r);
      if (shown(last, r) && last.scrollWidth <= last.clientWidth + 1 && last.scrollHeight <= last.clientHeight + 2
        && p.left <= r.left + 1 && p.right >= r.right - 1 && p.top <= r.top + 2 && p.bottom >= r.bottom - 2) continue;
    }
    if (el.clientWidth < 2 * parseFloat(style.fontSize)) more.push(`${el.clientWidth} px left for the name: ${say(el)}`);
  }
  // t-19369: the bottom bar's five names are the way around the phone: whole at every text size.
  for (const el of document.querySelectorAll('[data-phone-tab] .truncate')) if (shown(el, el.getBoundingClientRect()) && el.scrollWidth > el.clientWidth) more.push(`a place's name is cut: ${say(el)}`);
  for (const el of document.querySelectorAll('[data-sign-in] li .truncate')) if (el.scrollWidth > el.clientWidth + 1 && getComputedStyle(el).textOverflow === 'ellipsis') more.push(`the way to sign in is cut: ${say(el)}`);
  for (const el of document.querySelectorAll('header *')) {
    const words = [...el.childNodes].some((n) => n.nodeType === Node.TEXT_NODE && n.data.trim());
    const r = el.getBoundingClientRect();
    if (words && shown(el, r) && r.top < -1) more.push(`${Math.round(-r.top)} px above the screen: ${say(el)}`);
  }
  // Said, not failed: a control under 24 px either way (WCAG 2.5.8), to hold two versions side by side. A link in a sentence is exempt.
  const small = controls.filter((el) => !(el.matches('a') && getComputedStyle(el).display === 'inline')).map((el) => [el, el.getBoundingClientRect()])
    .filter(([, r]) => r.width < 23.5 || r.height < 23.5).map(([el, r]) => `${Math.round(r.width)} x ${Math.round(r.height)} px ${say(el)}`);
  // The page can fit while a menu escapes its own card or a colour covers the next target.
  const inside = [];
  // What a task's card says stays in the card: the lane round it scrolls, so its edge alone does not say so.
  for (const card of document.querySelectorAll('[data-task-id]')) {
    const edge = card.getBoundingClientRect();
    const out = new Set();
    for (const el of card.querySelectorAll('*')) {
      if (![...el.childNodes].some((n) => n.nodeType === Node.TEXT_NODE && n.data.trim()) || !shown(el, el.getBoundingClientRect())) continue;
      const cut = frameOf(el, true);
      if (cut.box && card.contains(cut.box) && cut.box.getBoundingClientRect().right <= edge.right + 1) continue;
      const over = Math.round(Math.max(...wordRects(el).map((r) => r.right)) - edge.right);
      if (over > 1) out.add(`${over} px beyond its task's card: ${say(el)}`);
    }
    inside.push(...out);
  }
  if (route === 'machine-settings' && touch) {
    const dots = [...document.querySelectorAll('.machine-colour__swatch > span')].filter((el) => shown(el, el.getBoundingClientRect()));
    if (dots.length < 2) inside.push('no frame colour choices to check');
    for (const dot of dots) {
      const r = dot.getBoundingClientRect();
      const b = dot.parentElement.getBoundingClientRect();
      // Leave space for the selected colour's 3.5 px ring on every side.
      if (Math.min(r.left - b.left, b.right - r.right, r.top - b.top, b.bottom - r.bottom) < 3.4)
        inside.push(`frame colour and ring exceed target: ${r.width} in ${b.width}`);
    }
  }
  if (route === 'project-tasks' || route === 'project-doing') {
    const heads = [...document.querySelectorAll('.board-card__head')].filter((el) => shown(el, el.getBoundingClientRect()));
    if (route === 'project-doing' && !heads.some((h) => h.querySelector(':scope > span.tabular-nums'))) inside.push('no elapsed time to check');
    if (!heads.length) inside.push('no task cards to check');
    for (const head of heads) {
      const menu = head.querySelector('[aria-haspopup="menu"]');
      const card = head.closest('[data-task-id]').getBoundingClientRect();
      const r = menu?.getBoundingClientRect();
      if (!r || r.left < card.left - 1 || r.right > card.right + 1 || (touch && Math.min(r.width, r.height) < 43.5))
        inside.push(`task menu missing, too small or outside card: ${say(head)} (${r?.width} × ${r?.height}, right ${r?.right} vs ${card.right})`);
    }
  }
  const seen = new Map();
  for (const one of out) if (!seen.has(one.el) || seen.get(one.el).over < one.over) seen.set(one.el, one);
  return {
    faults: [...[...seen.values()].map(({ el, over, by }) => `cut ${over} px by ${by}: ${say(el)}`), ...inside, ...pills, ...overlaps, ...alone, ...broken, ...new Set(still), ...new Set(more)],
    page: Math.round(document.documentElement.scrollWidth - width),
    texts: document.body.innerText.trim().length,
    small,
  };
}

// The development server, not a build: the sample pages are there, and a build needs gigabytes of memory for the same drawing.
const web = join(root, 'apps/web');
const server = await createServer({ root: web, configFile: join(web, 'vite.config.ts'), logLevel: 'error',
  plugins: [
    // The sample tasks have owners but no claim time. Exercise the real elapsed-time label too.
    { name: 'task-time', enforce: 'pre', transform: (code, id) => id.split('?')[0].endsWith('/src/fixtures.ts')
      ? code + "\nfor (const task of demoBoards[0]?.tasks ?? []) if (task.status === 'claimed') task.claimAt = Date.now() - 3_720_000;" : undefined },
    { name: 'more-steps', enforce: 'pre', transform: (code, id) => (id.split('?')[0].endsWith('/src/demoChat.ts')
    ? code.replace('export function demoTerminalConversation', 'function demoTerminalConversation') + moreSteps : undefined) }],
  server: { host: '127.0.0.1', port: 0, strictPort: false, hmr: false, watch: null } });
await server.listen();
const base = `http://127.0.0.1:${server.httpServer.address().port}/`;
let failed = 0;
let walked = 0;
// The rule for an agent's name of two halves, on names made for it: only one whose second half is whole and in sight passes.
async function nameControls(page) {
  const name = ({ width = 90, last = '', mark = 'data-agent-name-last', box = '' }) => `<div style="overflow:hidden;width:300px;${box}"><span class="pane-name" style="display:flex;overflow:hidden;white-space:nowrap;text-overflow:ellipsis;font-size:50px;width:${width}px"><span style="order:1;flex:none">codex · </span><span class="pane-name__last" ${mark} style="flex:none;font-size:20px;${last}">teal</span></span></div>`;
  for (const [what, html, red] of [
    ['a second half whole and in sight', name({}), false],
    ['a box round it that cuts it', name({ box: 'width:20px' }), true],
    ['a second half that is cut itself', name({ last: 'overflow:hidden;width:14px' }), true],
    ['a pane\'s label, no agent\'s name', name({ mark: '' }), true],
  ]) {
    await page.setContent(html);
    const { faults: found } = await page.evaluate(faults, { route: 'names', touch: false });
    const is = found.some((line) => line.includes('left for the name'));
    if (is !== red) failed++;
    console.log(`${is === red ? 'ok  ' : 'FAIL'} name: ${what} is ${is ? 'red' : 'green'}`);
  }
}
try {
  for (const { scale, own, touch, height, widths, ready } of WINDOWS) {
    const browser = await launch(pw, { executablePath: exe, args: ['--no-sandbox', `--blink-settings=defaultFontSize=${own ? 16 : 16 * scale}`] });
    try {
      for (const scheme of shots ? ['dark', 'light'] : ['dark']) {
        const ctx = await browser.newContext({ viewport: { width: widths[0], height }, hasTouch: touch, colorScheme: scheme, reducedMotion: 'reduce' });
        await ctx.clock.setFixedTime(new Date('2026-12-31T10:00:00Z')); // two versions' pictures differ by what they draw, not by the hour
        ctx.on('weberror', (error) => { failed++; console.log(`FAIL ${scheme} ${error.error().message}`); });
        const demo = await ctx.newPage();
        await ctx.addInitScript(() => { if (location.protocol === 'http:') localStorage.setItem('ui.language', 'tr'); });
        if (walked === 0) await nameControls(demo);
        for (const width of widths) {
          await demo.setViewportSize({ width, height });
          const grow = async (page) => { if (own || engine === 'webkit') await page.evaluate((to) => document.documentElement.style.setProperty('--text-scale', to, 'important'), scale); };
          await demo.goto(`${base}#/demo`, { timeout: 120_000 });
          await demo.waitForSelector(ready, { timeout: 120_000 });
          await grow(demo);
          for (const [name, place] of own ? [...PAGES.filter(([page]) => /^agent(-asks|-steps)?$/.test(page)), ...PLACES, ...OPENED] : touch ? [...PAGES, ...OPENED] : PAGES) {
            const page = place.url ? await ctx.newPage() : demo; // the gallery is big: its page goes when it is read
            if (place.url) {
              await page.setViewportSize({ width, height });
              await page.goto(`${base}${place.url}`, { timeout: 120_000 });
              if (place.url.endsWith('#/demo')) await page.waitForSelector(ready, { timeout: 120_000 });
              await grow(page);
              await page.waitForLoadState('networkidle'); // a part that lands above the button moves it between press and release (WebKit): the press is lost
              await place.open?.(page);
              await page.locator(place.part).first().waitFor({ timeout: 120_000 });
              await page.waitForLoadState('networkidle'); // parts that load late draw the gallery anew
              await page.waitForTimeout(700);
              await page.evaluate(alone, [place.part, !!place.end]);
            } else {
              await page.evaluate((to) => { location.hash = to; }, place);
            }
            await page.evaluate(async () => { await document.fonts.ready; });
            await page.waitForLoadState('networkidle'); // a page's own part loads on its first visit
            await page.waitForTimeout(350);
              // On a desktop an agent's page has another agent's request in front of it: it is read on that agent's own page, and waits on the others.
            const later = page.getByRole('alertdialog').getByRole('button', { name: 'Sonra', exact: true });
            if (!place.url && name !== 'agent-asks' && await later.count()) { await later.click(); await page.waitForTimeout(350); }
            if (PRESS[name]) { await PRESS[name](page); await page.waitForTimeout(350); }
            const size = await page.evaluate(() => getComputedStyle(document.documentElement).fontSize);
            const { faults: found, page: wider, texts, small } = await page.evaluate(faults, { route: name, touch });
            if (place.url && !await page.locator(place.part).first().isVisible()) found.unshift('the sample is not there');
            const ok = found.length === 0 && wider <= 1 && size === `${16 * scale}px` && texts > 20;
            walked++;
            if (!ok) failed++;
            if (scheme === 'dark' || !ok) console.log(`${ok ? 'ok  ' : 'FAIL'} ${width} ${name}${wider > 1 ? `, the page is ${wider} px too wide` : ''}${size === `${16 * scale}px` ? '' : `, text ${size}`}`);
            for (const line of ok ? [] : found.slice(0, 40)) console.log(`       ${line}`);
            if (!ok && found.length > 40) console.log(`       and ${found.length - 40} more`);
            if (scheme === 'dark') for (const line of small) console.log(`  small ${line}`);
            if (shots && place.url) for (let i = 0; i < 2; i++) { await page.evaluate(alone, [place.part, !!place.end]); await page.waitForTimeout(350); } // reading it at half its size moved it
            if (shots) await page.screenshot({ path: join(shots, `large-text-${own ? 'own-' : ''}${name}-${width}-${scheme}.png`) });
            if (page !== demo) await page.close();
          }
        }
        await ctx.close();
      }
    } finally {
      await browser.close();
    }
  }
} finally {
  await server.close();
}
console.log(`${walked - failed} of ${walked} pages whole`);
process.exit(failed ? 1 : 0);
