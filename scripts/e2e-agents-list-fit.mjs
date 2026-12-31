// Real-DOM check for the Agents list in the window shell (t-4238, UI round 3, R3-1). The 0.3.60 shots showed a project's head cut to "we…"
// by its counts, an agent that needs you listed twice (in a Needs you group and in its project), and cards whose second line was a row of
// cryptic facts ("m.  La…", a people icon, "±1"). The list is drawn as the shell draws it, at its narrowest (220 px), default (288 px) and a
// wide (480 px) width, at 100 % and 125 %, dark and light, with the shots' fleet: a project open on two machines, one agent that needs you,
// two that work, one idle. Checks:
//   1. The project's name shows whole or at least its floor (12 characters, its own length when shorter); the counts lie inside the head,
//      never over the name. Where all the counts fit they are shown, else the one count (what needs you, with its shape).
//   2. The head's + and ⋯ take no room until the head is hovered, and then show.
//   3. Each agent is listed once; the one that needs you comes first in its project.
//   4. A card's second line shows one fact: what the agent asks, else its model and effort or its kind (t-5849). A compact context bar joins
//      it only with a session to measure (none here), never as an empty box (t-6626).
//   5. (t-4362, round 3 close audit gap 9) The projects with a running agent come first: a project kept in the list with no agent, added
//      last, is listed below them. "Agents on 2 machines have changes" is a mark in the project's head, its words in the head's
//      tooltip, never a note under it.
//
//   cd apps/web && npm ci && npm run gen
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/e2e-agents-list-fit.mjs
//   AGORA_SCREENSHOTS=docs/ux/screens PW_DIR=… node scripts/e2e-agents-list-fit.mjs   # also writes agents-list-fit-{220,288}-{dark,light}.png
//
// Build the in-memory page once, in a folder of this run's own.
import { createRequire } from 'node:module';
import { join, resolve } from 'node:path';
import { mkdirSync, readFileSync, readdirSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { launch } from './e2e-engine.mjs';
import { serveBuild } from './vite-server.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
const web = join(root, 'apps/web');
const pw = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
const shots = process.env.AGORA_SCREENSHOTS ? resolve(root, process.env.AGORA_SCREENSHOTS) : '';
if (shots) mkdirSync(shots, { recursive: true });

const virtual = `
import { createElement as h } from 'react';
import { createRoot } from 'react-dom/client';
import { Explorer } from '/src/components/Explorer.tsx';
import { languageReady, setLanguage, t } from '/src/i18n.ts';
import '/src/design/app.css';
import '/src/shell/shell.css';
import { initTheme } from '/src/themes/store.ts';
initTheme();
setLanguage(new URLSearchParams(location.search).get('lang') ?? 'en');
// Another language than English comes in a file of its own: the list is drawn once, in it.
await languageReady();
const now = Date.now();
const base = { machine: 'Laptop', machineId: 'laptop', workspace: '/w/webshop', project: 'webshop', projectId: 'id:webshop', preview: '', branch: 'main', since: now - 24000 };
const fleet = [
  { ...base, id: 'laptop/a3', name: 'shell · teal', kind: 'shell', accent: 'var(--agent-teal)', state: 'idle', filesChanged: 1, shared: true },
  { ...base, id: 'build/a1', name: 'codex · slate', kind: 'codex', accent: 'var(--agent-slate)', state: 'working', machine: 'Build server', machineId: 'build', since: now - 20000 },
  { ...base, id: 'laptop/a2', name: 'codex · amber', kind: 'codex', accent: 'var(--agent-amber)', state: 'working', branch: 'cart', filesChanged: 1, shared: true, since: now - 20000 },
  { ...base, id: 'laptop/a1', name: 'claude-code · mint', kind: 'claude', accent: 'var(--agent-mint)', state: 'needs-you', filesChanged: 1, shared: true },
  // A second project with a long name, so the name's 12-character floor is what holds.
  { ...base, id: 'laptop/b1', name: 'codex · rose', kind: 'codex', accent: 'var(--agent-rose)', state: 'working', workspace: '/w/portal', project: 'customer-portal-backend', projectId: 'id:portal', since: now - 60000 },
  { ...base, id: 'build/b2', name: 'claude-code · sky', kind: 'claude', accent: 'var(--agent-sky)', state: 'needs-you', workspace: '/w/portal', project: 'customer-portal-backend', projectId: 'id:portal', machine: 'Build server', machineId: 'build' },
];
const doing = { 'laptop/a1': 'wants to run a command', 'build/a1': 'Write the release notes', 'build/b2': 'wants to edit 3 files' };
const machines = [
  { id: 'laptop', name: 'Laptop', os: 'linux', online: true, agentsRunning: 3, lastSeenMs: now },
  { id: 'build', name: 'Build server', os: 'linux', online: true, agentsRunning: 1, lastSeenMs: now },
];
// By machine: two long names, one of them offline, so its head holds the name's floor, the offline time and the counts.
if (new URLSearchParams(location.search).get('by') === 'machine') { Object.assign(machines[0], { name: 'development-laptop-01', online: false, lastSeenMs: now - 7300000 }); machines[1].name = 'continuous-build-server'; }
// t-15613: two agents with one number on two machines, one of them with a long name (agent-304's dense demo): each row says its machine
// before "#7" only where no group names it, and that machine gives way before the agent's name does.
if (new URLSearchParams(location.search).get('numbers') === '1') {
  machines[1].name = 'Berlin-Render-Farm-Node-With-A-Very-Long-Host-Name-07';
  for (const a of fleet) if (a.machineId === 'build') a.machine = machines[1].name;
  fleet.push({ ...base, id: 'build/agent-7', name: 'claude-code · sky 2', kind: 'claude', accent: 'var(--agent-sky)', state: 'needs-you', machine: machines[1].name, machineId: 'build' },
    { ...base, id: 'laptop/agent-7', name: 'codex · mint', kind: 'codex', accent: 'var(--agent-mint)', state: 'working' });
  doing['build/agent-7'] = 'wants to run a command';
}
const spread = new Map([['id:webshop', { machines: ['Laptop', 'Build server'], agents: 4, changing: 2 }], ['id:portal', { machines: ['Laptop', 'Build server'], agents: 2, changing: 0 }]]);
const noop = () => {};
const params = new URLSearchParams(location.search);
const width = Number(params.get('w') ?? 288);
const selected = params.has('selected');
const projects = selected ? [['id:webshop', { name: 'webshop', machines: new Set(['laptop']) }]] : [];
createRoot(document.getElementById('root')).render(
  h('div', { id: 'list', className: 'shell-side bg-surface-1 text-ink', style: { width: width + 'px', height: '560px', display: 'flex', flexDirection: 'column' } },
    h(Explorer, { embedded: true, by: params.get('by') ?? 'project', onBy: noop, spread, fleet, machines, open: [], current: 'laptop/a3', projects, project: selected ? 'id:webshop' : '', onProject: noop,
      onToggle: noop, onStart: noop, onCollapse: noop, onDismiss: noop, doingOf: (a) => doing[a.id] })));
window.__words = { lang: document.documentElement.lang, changing: t('fleet-project-changing', { count: 2 }) };
window.__ready = true;
`;
const server = await serveBuild({ name: 'agents-list-fit', source: virtual });
const base = `http://127.0.0.1:${server.port}/__agents-list-fit.html`;
// Match the full-window harness: headless Chromium otherwise hides native bars, concealing the width this check must cover.
const browser = await launch(pw, { executablePath: exe, args: ['--no-sandbox'],
  ...(process.env.AGORA_SCROLLBARS ? { ignoreDefaultArgs: ['--hide-scrollbars'] } : {}) });
let failed = 0;
// ALL_TR=1: the Turkish pass over everything the English one measures.
const ALL = process.env.ALL_TR === '1';
const LANGS = ['en', 'tr'];
const RUNS = ALL ? [['en', 'dark'], ['en', 'light'], ['tr', 'dark'], ['tr', 'light']] : [['en', 'dark'], ['en', 'light'], ['tr', 'dark']];
const said = (lang) => (lang === 'en' ? '' : 'Turkish, ');
// One dark and one light theme of the usual layout, more of each kind of colour, and the flat layout (Classic).
// ALL_THEMES=1 takes every starter theme, in each scheme it has.
const starter = (name) => JSON.parse(readFileSync(join(web, `src/themes/starter/${name}.json`), 'utf8'));
const names = process.env.ALL_THEMES === '1' ? readdirSync(join(web, 'src/themes/starter')).filter((f) => f.endsWith('.json')).map((f) => f.slice(0, -5)) : ['classic', 'gruvbox', 'parchment'];
const HOVER_THEMES = [['dark'], ['light'], ...names.flatMap((name) => ['dark', 'light'].filter((s) => starter(name)[s] || starter(name).scheme === s).map((s) => [s, name]))];
// Wait for what the check reads: the head and its buttons have painted the new state
// and their colour transitions are over. A reduced-motion page often has none at all.
const painted = head => head.evaluate(async element => {
  await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
  const changes = element.getAnimations({ subtree: true }).filter(a => a instanceof CSSTransition);
  await Promise.all(changes.map(a => a.finished.catch(() => {})));
});

// What a head paints, measured in the page: every ground from the window down laid over the one before, then the contrast of each word
// and icon with it. A script of its own in the page, so it uses nothing from here.
const readHead = (head) => {
  const cx = Object.assign(document.createElement('canvas'), { width: 1, height: 1 }).getContext('2d', { willReadFrequently: true });
  const paint = (colours) => { cx.clearRect(0, 0, 1, 1); for (const c of ['#fff', ...colours]) { cx.fillStyle = c; cx.fillRect(0, 0, 1, 1); } return [...cx.getImageData(0, 0, 1, 1).data].slice(0, 3); };
  const grounds = (el) => { const all = []; for (let e = el; e; e = e.parentElement) all.unshift(getComputedStyle(e).backgroundColor); return all; };
  const light = (rgb) => { const [r, g, b] = rgb.map((v) => { const c = v / 255; return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4; }); return 0.2126 * r + 0.7152 * g + 0.0722 * b; };
  const ratio = (a, b) => (Math.max(light(a), light(b)) + 0.05) / (Math.min(light(a), light(b)) + 0.05);
  const on = (el, colour) => { const under = grounds(el); return ratio(paint([...under, colour ?? getComputedStyle(el).color]), paint(under)); };
  const seen = (el) => { for (let e = el; e && e !== head.parentElement; e = e.parentElement) { const c = getComputedStyle(e); if (c.display === 'none' || c.visibility === 'hidden' || c.opacity === '0' || e.classList.contains('sr-only')) return false; } return el.getClientRects().length > 0; };
  const holds = (el) => [...el.childNodes].some((n) => n.nodeType === 3 && n.textContent.trim());
  const all = [...head.querySelectorAll('*')].filter(seen);
  const actions = head.querySelector('[data-group-actions]');
  const focused = document.activeElement;
  const ring = actions?.contains(focused) && focused.matches(':focus-visible') ? getComputedStyle(focused).outlineColor : undefined;
  return { name: head.querySelector('[data-group-name]').textContent, ground: paint(grounds(head)), line: getComputedStyle(head).boxShadow,
    words: all.filter((el) => !el.closest('svg') && holds(el)).map((el) => on(el)), icons: all.filter((el) => el.matches('[data-group-actions] svg')).map((el) => on(el)),
    ring: ring && on(focused.parentElement, ring) };
};
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed++; };

try {
  // Detailed and a selected project used to leave a zero-width input in the default sidebar.
  {
    const page = await browser.newPage();
    await page.goto(`${base}?w=288&by=project&lang=tr&selected=1`);
    await page.locator('[data-list-view-menu] button').click();
    await page.locator('[role=menuitemradio][data-label="Ayrıntılı"]').click();
    await page.evaluate(() => document.fonts.ready);
    const field = page.locator('.agent-list-head input');
    const width = await field.evaluate(el => el.getBoundingClientRect().width);
    check(width >= 40, `Detailed filter with a selected project: ${width}px`);
    await page.close();
  }
  // The heads by machine: the counts stay inside the head, and the offline time is whole or not there (it pushed the count of what needs
  // you out of the list at 220 px). In Turkish it is longer ("çevrimdışı · 2 sa.") and leaves at 288 px too; the dot and the tooltip say it.
  for (const lang of LANGS) for (const width of [220, 240, 260, 288, 390]) {
    const page = await browser.newPage();
    await page.goto(`${base}?w=${width}&by=machine&lang=${lang}`);
    await page.waitForFunction(() => window.__ready === true && document.querySelectorAll('[data-agent-row]').length > 0);
    await page.evaluate(() => document.fonts.ready);
    await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
    for (const h of await page.$$eval('[data-machine-id] > .ide-group__head', (all) => all.map((head) => {
      const right = head.getBoundingClientRect().right;
      const counts = head.querySelector('[data-group-counts-one]') ?? head.querySelector('[data-group-counts-wide]');
      const name = head.querySelector('[data-group-name]');
      const seen = head.querySelector('[data-last-seen]');
      const words = (seen?.lastElementChild ?? seen)?.getBoundingClientRect();
      const box = seen?.getBoundingClientRect();
      const inside = !seen || (words.top < box.bottom - 1);
      return { name: name.textContent, spare: Math.round(right - counts.getBoundingClientRect().right), floor: parseFloat(getComputedStyle(name).minWidth.replace(/^\D+/, '')), shown: name.clientWidth,
        seen: !seen ? 'online' : !inside ? 'left out' : words.left >= box.left - 1 && words.right <= box.right + 1 ? 'whole' : 'cut' };
    }))) check(h.spare >= 0 && h.shown >= Math.floor(h.floor) && h.seen !== 'cut' && (width < (lang === 'en' ? 288 : 390) || h.seen !== 'left out'),
      `${said(lang)}${width} px, by machine, ${h.name}: the counts are inside the head (${h.spare} px to its end), the name keeps its floor, the offline time is ${h.seen}`);
    if (process.env.ZZP) await page.locator('#list').screenshot({ path: `${process.env.ZZP}-${width}.png` });
    await page.close();
  }
  // t-15613: a long machine name never pushes the agent's own name out of its row. Under its machine the row says "#7" alone; elsewhere
  // (Needs you, a project) the machine before "#7" is cut first, whole in the tooltip.
  for (const lang of LANGS) for (const by of ['machine', 'project']) for (const width of [220, 288]) {
    const page = await browser.newPage();
    await page.goto(`${base}?w=${width}&by=${by}&lang=${lang}&numbers=1`);
    await page.waitForFunction(() => window.__ready === true && document.querySelectorAll('[data-agent-row]').length > 0);
    await page.evaluate(() => document.fonts.ready);
    await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
    const rows = await page.$$eval('[data-agent-row]', (all) => all.flatMap((row) => {
      const number = row.querySelector('[data-agent-number]');
      const name = row.querySelector('[data-agent-name]');
      if (!number || !name) return [];
      const shownNumber = number.querySelector('[aria-hidden]');
      // Its machine is the part that is cut (`fit`): the span inside, before " #N".
      const machinePart = shownNumber.firstElementChild ?? shownNumber;
      return [{ id: row.dataset.agentRow, underMachine: !!row.closest('[data-machine-id]'), text: shownNumber.textContent, full: number.title,
        nameShown: name.clientWidth, nameFull: name.scrollWidth, floor: parseFloat(getComputedStyle(row).fontSize) * 6,
        numberShown: machinePart.clientWidth, numberFull: machinePart.scrollWidth, inside: number.getBoundingClientRect().right <= row.getBoundingClientRect().right + 0.5 }];
    }));
    check(rows.length >= 2, `${said(lang)}${width} px, by ${by}, numbers: ${rows.length} rows with a number`);
    for (const r of rows) {
      check(r.nameShown + 1 >= Math.min(r.nameFull, r.floor), `${said(lang)}${width} px, by ${by}, ${r.id}: its name shows ${r.nameShown}/${r.nameFull} px (at least ${Math.round(r.floor)} or whole)`);
      check(r.inside && r.full === r.id, `${said(lang)}${width} px, by ${by}, ${r.id}: the number "${r.text}" lies inside the row, its tooltip ${r.full}`);
      if (r.underMachine) check(/^#\d+$/.test(r.text.trim()), `${said(lang)}${width} px, by machine, ${r.id}: under its machine the row says "${r.text.trim()}", not the machine again`);
      else check(r.text.includes('#7') && (r.nameShown + 1 >= r.nameFull || r.numberShown < r.numberFull), `${said(lang)}${width} px, by ${by}, ${r.id}: "${r.text}" names its machine, and that is cut before the name`);
    }
    if (process.env.ZZP) await page.locator('#list').screenshot({ path: `${process.env.ZZP}-numbers-${by}-${lang}-${width}.png` });
    await page.close();
  }
  // Turkish words are longer: a second pass in dark over the narrow widths and one look, not everything twice.
  for (const [lang, scheme] of RUNS) {
    // The last case draws the list first in a wider fallback font and lets Inter arrive late, as a cold CI runner does (CI run
    // 50102717141 on 833d5cd33): the counts must unfold once the font that fits them has come, though the head's box never changed.
    for (const [scale, width, late] of [[1, 220], [1, 288], [1, 480], [1.25, 220], [1.25, 288], [1.25, 288, true]]) {
      const label = `${said(lang)}${scheme} ${Math.round(scale * 100)} % ${width} px${late ? ', Inter late after a wider fallback' : ''}`;
      const ctx = await browser.newContext({ viewport: { width: Math.round(1920 / scale), height: Math.round(1080 / scale) }, deviceScaleFactor: scale, colorScheme: scheme });
      const page = await ctx.newPage();
      if (late) {
        await page.route(/\.woff2(\?|$)/, async (route) => { await new Promise((r) => setTimeout(r, 1500)); await route.continue(); });
        await page.addInitScript(() => {
          const s = document.createElement('style');
          s.textContent = "@font-face { font-family: 'Wide fallback'; src: local('DejaVu Sans'), local('Liberation Sans'), local('Arial'); size-adjust: 125%; } * { font-family: 'Inter Variable', 'Wide fallback' !important; }";
          const put = () => { if (document.head && !s.isConnected) document.head.append(s); };
          put();
          new MutationObserver(put).observe(document, { childList: true, subtree: true });
        });
      }
      await page.addInitScript((s) => {
        localStorage.setItem('agora.theme', s);
        // A project kept in the person's list with no agent, added after every agent here started.
        localStorage.setItem('agora.projects.v1', JSON.stringify({ 'agora-projects': 1, projects: { 'id:api': { name: 'api', folders: [], pinned: false, at: Date.now() } } }));
      }, scheme);
      await page.goto(`${base}?w=${width}&lang=${lang}`);
      await page.waitForFunction(() => window.__ready === true && document.querySelectorAll('[data-agent-row]').length > 0);
      const words = await page.evaluate(() => window.__words);
      check(words.lang === lang, `${label}: the list is drawn in ${words.lang}`);
      await page.evaluate(() => document.fonts.ready);
      // A head measures again when a font finishes loading; give that one frame to draw.
      await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
      const heads = await page.$$eval('[data-project-row]', (btns) => btns.map((btn) => {
        const r = (el) => el.getBoundingClientRect();
        const name = btn.querySelector('[data-group-name]');
        const counts = btn.querySelector('[data-group-counts]');
        const wide = btn.querySelector('[data-group-counts-wide]');
        const drawn = (c) => getComputedStyle(c).display !== 'none' && getComputedStyle(c).visibility !== 'hidden' && !c.classList.contains('sr-only');
        const shown = [...counts.children].find(drawn);
        return { name: name.textContent, shown: name.clientWidth, full: name.scrollWidth, floor: parseFloat(getComputedStyle(name).minWidth.replace(/^\D+/, '')),
          nameRight: r(name).right, countsLeft: r(shown).left, countsRight: r(shown).right, head: r(btn).right, wide: drawn(wide),
          // What the counts and the name's floor need, and what the head has beside its icons: measured here from the layout, not from the
          // product's own fold decision, so the check holds with any font (a runner's DejaVu Sans is wider than the pinned Noto Sans).
          need: wide.scrollWidth + parseFloat(getComputedStyle(name).minWidth.replace(/^\D+/, '')),
          room: btn.clientWidth - parseFloat(getComputedStyle(btn).paddingLeft) - parseFloat(getComputedStyle(btn).paddingRight) - (parseFloat(getComputedStyle(btn).columnGap) || 0)
            - [...btn.children].filter((c) => c !== counts && c !== name && getComputedStyle(c).position !== 'absolute')
              .reduce((sum, c) => sum + c.getBoundingClientRect().width + (parseFloat(getComputedStyle(btn).columnGap) || 0), 0),
          box: Math.round(btn.clientWidth - parseFloat(getComputedStyle(btn).paddingLeft) - parseFloat(getComputedStyle(btn).paddingRight)) };
      }));
      for (const head of heads) {
      check(head.shown + 1 >= Math.min(head.full, head.floor - 0.5), `${label}: "${head.name}" shows ${head.shown}/${head.full} px, floor ${head.floor} px`);
      check(head.countsLeft >= head.nameRight - 0.5 && head.countsRight <= head.head + 0.5, `${label}: the counts (${head.wide ? 'all' : 'one'}) lie beside the name, inside the head`);
      // All the counts show wherever they and the name's floor fit beside the icons (at 288 px with the pinned fonts they do; with a wider
      // font they may not, and the one count shows instead: the contract is fit or fold, never fold with room to spare). At 480 px the
      // room is plenty in any font, so there they must show, and a head that always folded would fail here.
      if (width >= 288 && head.name === 'webshop') check(head.wide || head.need > head.room + 0.5, `${label}: all the counts show at ${width} px unless they and the name's floor do not fit (need ${Math.round(head.need)} px, room ${Math.round(head.room)} px, the head's box is ${head.box} px)`);
      if (width >= 480 && head.name === 'webshop') check(head.wide, `${label}: all the counts show at ${width} px (the head's box is ${head.box} px)`);
      }
      const actions = await page.$eval('[data-group-actions]', (el) => ({ opacity: getComputedStyle(el).opacity, position: getComputedStyle(el).position }));
      check(actions.opacity === '0' && actions.position === 'absolute', `${label}: the head's + and ⋯ are hidden and take no room (${JSON.stringify(actions)})`);
      await page.hover('[data-project-row]');
      await page.waitForTimeout(250);
      check((await page.$eval('[data-group-actions]', (el) => getComputedStyle(el).opacity)) === '1', `${label}: hovering the head shows its + and ⋯`);
      await page.mouse.move(0, 0);
      await page.waitForTimeout(250);
      const rows = await page.$$eval('[data-agent-row]', (els) => els.map((row) => {
        const facts = row.querySelector('[data-agent-facts]');
        const seen = [...facts.children].filter((c) => !c.classList.contains('sr-only') && getComputedStyle(c).display !== 'none').map((c) => c.textContent);
        return { id: row.dataset.agentRow, seen };
      }));
      const ids = rows.map((r) => r.id);
      check(new Set(ids).size === ids.length && ids.length === 6, `${label}: each agent is listed once (${ids.join(', ')})`);
      const firsts = await page.$$eval('[data-group]', (groups) => groups.map((g) => g.querySelector('[data-agent-row]')?.dataset.agentRow));
      check(firsts.includes('laptop/a1') && firsts.includes('build/b2'), `${label}: the agent that needs you is first in its project (${firsts.join(', ')})`);
      check(await page.locator('[data-needs-you]').count() === 0, `${label}: no Needs you group above the projects`);
      const order = await page.$$eval('[data-project-row]', (btns) => btns.map((b) => b.dataset.projectRow));
      check(order.length === 3 && order[2] === 'id:api', `${label}: the projects with running agents come first (${order.join(', ')})`);
      const changing = await page.$eval('[data-project-row="id:webshop"] [data-group-counts]', (c) => ({ title: c.title, mark: !!c.querySelector('[data-project-changing]') }));
      check(changing.mark && changing.title.includes(words.changing), `${label}: webshop's changes on two machines are a mark with its words in the tooltip`);
      check(await page.locator('[role=note]').count() === 0, `${label}: no note under a project's head`);
      for (const r of rows) check(r.seen.length === 1, `${label} ${r.id}: line two is one fact ${JSON.stringify(r.seen)}`);
      if (shots && scale === 1 && width !== 480) await page.locator('#list').screenshot({ path: join(shots, `agents-list-fit-${width}-${scheme}${lang === 'en' ? '' : `-${lang}`}.png`) });
      await ctx.close();
    }
  }
  // t-15521: the heads as cards. In every look and grouping, in both themes and down to 220 px, the name and the counts lie inside the head,
  // the head has its height, and its words read (4.5:1) on what it is filled with.
  for (const [lang, scheme] of RUNS) {
    const ctx = await browser.newContext({ viewport: { width: 1280, height: 900 }, colorScheme: scheme });
    for (const look of lang === 'en' || ALL ? ['tint', 'card', 'solid', 'line'] : ['card']) for (const by of ['machine', 'project', 'kind', 'state']) for (const width of [220, 288]) {
      const page = await ctx.newPage();
      await page.addInitScript(([s, l]) => {
        localStorage.setItem('agora.theme', s);
        localStorage.setItem('fleet.groupTitles.v1', JSON.stringify({ v: 1, all: l }));
      }, [scheme, look]);
      await page.goto(`${base}?w=${width}&by=${by}&lang=${lang}`);
      await page.waitForFunction(() => window.__ready === true && document.querySelectorAll('[data-title-look]').length > 0);
      await page.evaluate(() => document.fonts.ready);
      await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
      const heads = await page.$$eval('[data-title-look] > .ide-group__head', (all) => {
        const cx = Object.assign(document.createElement('canvas'), { width: 1, height: 1 }).getContext('2d', { willReadFrequently: true });
        const light = (colour) => {
          cx.fillStyle = colour; cx.fillRect(0, 0, 1, 1);
          const [r, g, b] = [...cx.getImageData(0, 0, 1, 1).data].map((v) => { const c = v / 255; return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4; });
          return 0.2126 * r + 0.7152 * g + 0.0722 * b;
        };
        return all.map((head) => {
          const ground = light(getComputedStyle(head).backgroundColor);
          const name = head.querySelector('[data-group-name]');
          const words = [name, head.querySelector('[data-group-counts]'), head.querySelector('[data-last-seen]')].filter(Boolean);
          const counts = head.querySelector('[data-group-counts-one]') ?? head.querySelector('[data-group-counts-wide]');
          const box = head.getBoundingClientRect();
          return { name: name.textContent, high: Math.round(box.height), spare: Math.round(box.right - counts.getBoundingClientRect().right), over: Math.round(counts.getBoundingClientRect().left - name.getBoundingClientRect().right),
            floor: name.clientWidth + 1 >= Math.min(name.scrollWidth, parseFloat(getComputedStyle(name).minWidth.replace(/^\D+/, ''))),
            contrast: Math.min(...words.map((w) => { const l = light(getComputedStyle(w).color); return (Math.max(l, ground) + 0.05) / (Math.min(l, ground) + 0.05); })) };
        });
      });
      const least = Math.min(...heads.map((h) => h.contrast));
      check(heads.length > 0 && heads.every((h) => h.high >= (look === 'card' ? 44 : 34) && h.spare >= 4 && h.over >= 0 && h.floor) && least >= 4.5,
        `${said(lang)}${scheme}, ${width} px, ${look} heads by ${by}: ${heads.length}, inside and whole, least contrast ${least.toFixed(2)}${heads.every((h) => h.contrast >= 4.5 && h.spare >= 4 && h.over >= 0 && h.floor) ? '' : ` ${JSON.stringify(heads)}`}`);
      if (shots) await page.locator('#list').screenshot({ path: join(shots, `group-titles-${look}-${by}-${width}-${scheme}${lang === 'en' ? '' : `-${lang}`}.png`) });
      await page.close();
    }
    await ctx.close();
  }
  // t-15591: a head under a real pointer, its button under the pointer and pressed, and its button reached by the keyboard without the
  // pointer: what is written on it reads (4.5:1; an icon and a focus ring 3:1) on what is really painted under it, and the head shows
  // that it is pointed at, still in its own colour. Every look, in themes of the two layouts.
  for (const [scheme, id] of HOVER_THEMES) {
    const theme = id ? `${id} ${scheme}` : scheme;
    const ctx = await browser.newContext({ viewport: { width: 1280, height: 900 }, colorScheme: scheme, reducedMotion: 'reduce' });
    for (const look of ['classic', 'tint', 'card', 'solid', 'line']) for (const by of ['machine', 'project', 'kind', 'state']) {
      const page = await ctx.newPage();
      await page.addInitScript(([s, i, l]) => {
        localStorage.setItem('agora.theme', s);
        if (i) localStorage.setItem('agora.theme.choice.v1', JSON.stringify({ dark: 'dark', light: 'light', [s]: `starter-${i}` }));
        localStorage.setItem('fleet.groupTitles.v1', JSON.stringify({ v: 1, all: l }));
      }, [scheme, id, look]);
      await page.goto(`${base}?w=288&by=${by}`);
      await page.waitForFunction(() => window.__ready === true && document.querySelectorAll('.ide-group__head [data-group-name]').length > 0);
      await page.evaluate(() => document.fonts.ready.then(() => new Promise((r) => setTimeout(r, 100))));
      // The theme asked for is the one that is on: a choice the window does not know would leave the default one here.
      const on = await page.evaluate(() => { const root = document.documentElement; return { layout: root.dataset.layout ?? 'canvas', accent: getComputedStyle(root).getPropertyValue('--accent').trim().toLowerCase() }; });
      const want = id ? { layout: starter(id).chrome?.layout ?? 'canvas', accent: (starter(id)[scheme] ?? starter(id)).tokens.accent.toLowerCase() } : on;
      if (on.layout !== want.layout || on.accent !== want.accent) { check(false, `${theme}: the theme is on (${JSON.stringify(on)}, asked for ${JSON.stringify(want)})`); await page.close(); continue; }
      const heads = page.locator('.ide-group__head:has([data-group-name])');
      const worst = {}, dull = [];
      let shown = 0;
      for (let i = 0; i < await heads.count(); i++) {
        const head = heads.nth(i);
        const button = head.locator('[data-group-actions] button').last();
        const acts = await button.count() > 0;
        const see = async (state) => {
          await painted(head);
          const m = await head.evaluate(readHead);
          shown++;
          worst[state] = Math.min(worst[state] ?? 99, ...m.words, ...m.icons.map((c) => c * 1.5));
          return m;
        };
        await page.mouse.move(700, 700);
        const rest = await see('rest');
        await head.hover({ position: { x: 60, y: 12 } });
        const over = await see('hover');
        // Pointed at, a head changes a little (its ground, or a line where its colour is the text's own), and stays nearer to its own colour than to any other ground.
        const moved = Math.hypot(...over.ground.map((v, n) => v - rest.ground[n]));
        if (look !== 'classic' && ((moved < 3 && over.line === rest.line) || moved > 60)) dull.push(`${rest.name} ${rest.ground} -> ${over.ground}`);
        if (shots && look !== 'classic' && by === 'project' && i === 0) await page.locator('#list').screenshot({ path: join(shots, `group-title-hover-${look}-${theme.replace(' ', '-')}.png`) });
        if (!acts) continue;
        await button.hover();
        await see('its button');
        await page.mouse.down();
        await see('pressed');
        await page.mouse.move(700, 700); await page.mouse.up();
        await page.keyboard.press('Escape');
        await page.mouse.move(700, 700);
        // Focus after a key is the keyboard's (WebKit on a Mac does not stop at buttons with Tab).
        await page.keyboard.press('Tab');
        await button.focus();
        const keys = await see('by keyboard');
        if (keys.ring === undefined) dull.push(`${rest.name}: no focus ring`);
        else worst.ring = Math.min(worst.ring ?? 99, keys.ring * 1.5);
        await page.evaluate(() => document.activeElement?.blur());
      }
      const least = Math.min(...Object.values(worst));
      check(shown > 0 && !dull.length && (look === 'classic' || least >= 4.5), `${theme}, ${look} heads by ${by}: readable under the pointer (${Object.entries(worst).map(([k, v]) => `${k} ${v.toFixed(2)}`).join(', ')})${dull.length ? `; not in its own colour or no change: ${dull.join('; ')}` : ''}`);
      await page.close();
    }
    await ctx.close();
  }
  // The solid look holds for any colour, with the words on it black or white, whichever reads better.
  for (const scheme of ['dark', 'light']) {
    const ctx = await browser.newContext({ viewport: { width: 1280, height: 900 }, colorScheme: scheme, reducedMotion: 'reduce' });
    const page = await ctx.newPage();
    await page.addInitScript((s) => {
      localStorage.setItem('agora.theme', s);
      localStorage.setItem('fleet.groupTitles.v1', JSON.stringify({ v: 1, all: 'solid' }));
    }, scheme);
    await page.goto(`${base}?w=288&by=project`);
    const head = page.locator('[data-title-look=solid] > .ide-group__head').first();
    await head.waitFor();
    for (const [colour, ink, away] of [['#ffffff', '#000', '#fff'], ['#000000', '#fff', '#000'], ['#ffe600', '#000', '#fff'], ['#757575', '#fff', '#000'], ['#777777', '#000', '#fff'], ['#e00000', '#fff', '#000'], ['#0000ff', '#fff', '#000']]) {
      await page.mouse.move(700, 700);
      await head.evaluate((h, [c, i, a]) => { for (const [k, v] of [['--group-colour', c], ['--group-ink', i], ['--group-lift', `color-mix(in oklab, ${a} 14%, ${c})`]]) h.parentElement.style.setProperty(k, v); }, [colour, ink, away]);
      const read = async () => { await painted(head); const m = await head.evaluate(readHead); return { least: Math.min(...m.words, ...m.icons.map((c) => c * 1.5)), line: await head.evaluate((h) => getComputedStyle(h).boxShadow) }; };
      const rest = await read();
      await head.hover({ position: { x: 60, y: 12 } });
      const over = await read();
      await head.locator('[data-group-actions] button').last().hover();
      const button = await read();
      check(Math.min(rest.least, over.least, button.least) >= 4.5 && rest.line === 'none' && over.line !== 'none', `${scheme}, solid in ${colour}: readable at rest ${rest.least.toFixed(2)}, under the pointer ${over.least.toFixed(2)}, on its button ${button.least.toFixed(2)}, and seen to be pointed at`);
    }
    await ctx.close();
  }
  // A custom colour: five hard ones on machines, projects and states, in every look and both themes, at rest and under the pointer. The
  // words have 4.5:1 on the head, the group's mark, its folder and its line 3:1.
  const HARD = ['#ffff00', '#ffffff', '#000000', '#ff0000', '#808080'];
  for (const scheme of ['dark', 'light']) for (const look of ['tint', 'card', 'solid', 'line']) for (const by of ['machine', 'project', 'state']) for (const turn of by === 'state' ? [0, 2] : [0, 1, 3]) {
    const ctx = await browser.newContext({ viewport: { width: 1280, height: 900 }, colorScheme: scheme });
    const page = await ctx.newPage();
    await page.addInitScript(([s, l, hard]) => {
      const of = (ids) => Object.fromEntries(ids.map((id, i) => [id, hard[i % hard.length]]));
      localStorage.setItem('agora.theme', s);
      localStorage.setItem('fleet.groupTitles.v1', JSON.stringify({ v: 1, all: l, stateColours: of(['needs-you', 'working', 'idle']) }));
      localStorage.setItem('agora.machineColours.v1', JSON.stringify({ v: 1, machines: of(['laptop', 'build']) }));
      localStorage.setItem('agora.projectColours.v1', JSON.stringify({ v: 1, projects: of(['id:webshop', 'id:portal']) }));
    }, [scheme, look, [...HARD.slice(turn), ...HARD.slice(0, turn)]]);
    await page.goto(`${base}?w=288&by=${by}`);
    await page.waitForFunction(() => window.__ready === true && document.querySelectorAll('[data-title-look]').length > 0);
    await page.evaluate(() => document.fonts.ready.then(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)))));
    const least = { rest: 99, hovered: 99, mark: 99 };
    const heads = page.locator('[data-title-look] > .ide-group__head');
    for (let i = 0; i < await heads.count(); i++) for (const when of ['rest', 'hovered']) {
      if (when === 'hovered') { await heads.nth(i).hover(); await painted(heads.nth(i)); } else await page.mouse.move(900, 800);
      const got = await heads.nth(i).evaluate((head, lined) => {
        const cx = Object.assign(document.createElement('canvas'), { width: 1, height: 1 }).getContext('2d', { willReadFrequently: true });
        const light = (...colours) => {
          for (const c of colours) { cx.fillStyle = c; cx.fillRect(0, 0, 1, 1); }
          const [r, g, b] = [...cx.getImageData(0, 0, 1, 1).data].map((v) => { const c = v / 255; return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4; });
          return 0.2126 * r + 0.7152 * g + 0.0722 * b;
        };
        const ratio = (a, b) => (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
        const css = (el) => getComputedStyle(el);
        const ground = css(head).backgroundColor;
        const words = [head.querySelector('[data-group-name]'), head.querySelector('[data-group-counts]')].filter(Boolean).map((w) => ratio(light(css(w).color), light(ground)));
        const mark = head.querySelector('.group-title__mark');
        const marks = mark ? [ratio(light(css(mark.querySelector('svg') ?? mark).color), light(ground, css(mark).backgroundColor))] : [];
        if (lined) marks.push(ratio(light(css(head).borderBottomColor), light(ground)));
        return { words: Math.min(...words), marks: Math.min(99, ...marks) };
      }, look === 'line');
      least[when] = Math.min(least[when], got.words);
      least.mark = Math.min(least.mark, got.marks);
    }
    await page.mouse.move(900, 800);
    check(least.rest >= 4.5 && least.hovered >= 4.5 && least.mark >= 3, `${scheme}, ${look} heads by ${by} in hard colours from ${HARD[turn]}: words ${least.rest.toFixed(2)}, hovered ${least.hovered.toFixed(2)}, marks ${least.mark.toFixed(2)}`);
    if (shots) await page.locator('#list').screenshot({ path: join(shots, `custom-colour-${look}-${by}-${turn}-${scheme}.png`) });
    await ctx.close();
  }
  // t-13658: the counts grow while the head keeps its width (CI run 51255152750 waited 30 s for a fold that never came): they fold all the
  // same, and never squeeze the project's name.
  {
    const ctx = await browser.newContext({ viewport: { width: 1280, height: 900 }, colorScheme: 'dark' });
    const page = await ctx.newPage();
    await page.goto(`${base}?w=480`);
    const head = page.locator('[data-project-row="id:portal"]');
    await head.waitFor();
    await page.evaluate(() => document.fonts.ready.then(() => new Promise((r) => setTimeout(r, 300))));
    const before = await head.evaluate((h) => ({ width: h.offsetWidth, folded: !!h.querySelector('[data-folded]') }));
    await head.evaluate((h) => { h.querySelector('[data-group-counts-wide]').style.paddingInlineStart = '360px'; });
    const folded = await head.locator('[data-group-counts-one]').waitFor({ timeout: 3000 }).then(() => true, () => false);
    const width = await head.evaluate((h) => h.offsetWidth);
    check(!before.folded && folded && width === before.width, `the counts fold when they grow and the head does not (folded before ${before.folded}, after ${folded}; head ${before.width} -> ${width} px)`);
    // CI run 51499857285's picture check: a font that comes late gives the name's floor (in `ch`) its new width a frame after "loaded" under reduced motion, when neither
    // the head nor the counts change their box: only the name's own says so. The counts stayed wide for good, over the room there is.
    await page.reload();
    await head.waitFor();
    await page.evaluate(() => document.fonts.ready.then(() => new Promise((r) => setTimeout(r, 300))));
    const again = await head.evaluate((h) => ({ width: h.offsetWidth, folded: !!h.querySelector('[data-folded]') }));
    await head.evaluate((h) => { const name = h.querySelector('[data-group-name]'); name.style.minWidth = `${name.offsetWidth + 40}px`; });
    const byName = await head.locator('[data-group-counts-one]').waitFor({ timeout: 3000 }).then(() => true, () => false);
    const after = await head.evaluate((h) => h.offsetWidth);
    check(!again.folded && byName && after === again.width, `the counts fold when only the name's smallest width grows (folded before ${again.folded}, after ${byName}; head ${again.width} -> ${after} px)`);
    await ctx.close();
  }
} finally {
  await browser.close();
  await server.close();
}
console.log(failed ? `${failed} failed` : 'all ok');
process.exit(failed ? 1 : 0);
