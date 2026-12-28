// Real-DOM check and shots of the left list's groups (t-5122, the maintainer 2026-12-09: the groups ran together; ADR-0024 Amendment B
// S5, the makeover mockup the maintainer approved 2026-12-17: no card inside a card, so a group is a titled block, not a box). The list
// is drawn as the window shell draws it (Explorer, embedded) and as the old frame does (with its Needs you section), grouped by machine,
// project, kind and state, dark and light, at the side's narrowest (220 px), its default (288 px) and a phone's width (390 px), with a
// fleet on two machines and nine projects (one pinned, one the person removed, so its agent is under Other agents; long names among
// them), a third machine with no agent, one agent that needs you, one interrupted and one closed. Checks, for every frame, grouping,
// scheme and width:
//   1. Every group (and Other agents, Closed) is a titled block on the list's own surface, with no frame of its own: its first child
//      holds the group's name, in a heavier weight. A group with rows has a hairline under its title only where the window is drawn with
//      lines (Classic's flat layout, more contrast: `--edge`); in Nightfall it has none, as groups part by space and tone (ADR-0024
//      Amendment D, decision 3; N3a, 0a900eeeb).
//   2. Groups stand apart: at least 6 px between one group and the next in the shell (12 px in the old frame), beside the room under a
//      group's last row, so they never run together.
//   3. No row has a guide line of its own on its start side; every agent row lies inside its group. In the shell a group is a tree
//      (t-15767): its rows stand further in than its title, and one 1 px line joins the title and its rows. A group with one agent has none.
//   4. The row in front reads on the list: its background differs from the list's.
//   5. Nothing scrolls sideways.
//   6. With more contrast asked for, every group has its 1 px frame back.
//   A run at 288 px is drawn flat (`data-layout='flat'`, as Classic draws the window) for check 1's hairline.
//
//   cd apps/web && npm ci && npm run gen
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/screenshots-sidebar-groups.mjs
//   AGORA_SCREENSHOTS=docs/ux/screens PW_DIR=… node scripts/screenshots-sidebar-groups.mjs   # also writes sidebar-groups-{by}-{dark,light}.png
//                                                                                    # and sidebar-groups-old-project-{dark,light}.png
//   E2E_ENGINE=webkit …                                                                         # the same in WebKit
//
// Runs the web app's own Vite dev server on a free port with a page of its own made in memory (no files are added to apps/web).
import { createRequire } from 'node:module';
import { join, resolve } from 'node:path';
import { mkdirSync } from 'node:fs';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { engine, launch } from './e2e-engine.mjs';
import { watchNetwork } from './e2e-network.mjs';
import { createServer } from './vite-server.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
const web = join(root, 'apps/web');
const requireWeb = createRequire(join(web, 'package.json'));
const react = (await import(pathToFileURL(requireWeb.resolve('@vitejs/plugin-react')).href)).default;
const tailwind = (await import(pathToFileURL(requireWeb.resolve('@tailwindcss/vite')).href)).default;
const pw = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
const shots = process.env.AGORA_SCREENSHOTS ? resolve(root, process.env.AGORA_SCREENSHOTS) : '';
if (shots) mkdirSync(shots, { recursive: true });

const virtual = `
import { createElement as h } from 'react';
import { createRoot } from 'react-dom/client';
import { Explorer } from '/src/components/Explorer.tsx';
import { setLanguage } from '/src/i18n.ts';
import '/src/design/app.css';
import '/src/shell/shell.css';
import { initTheme } from '/src/themes/store.ts';
initTheme();
setLanguage('en');
const now = Date.now();
const base = { machine: 'Laptop', machineId: 'laptop', workspace: '/w/webshop', project: 'webshop', projectId: 'id:webshop', preview: '', branch: 'main', since: now - 24000 };
const fleet = [
  { ...base, id: 'laptop/a1', name: 'claude-code · mint', kind: 'claude', accent: 'var(--agent-mint)', state: 'needs-you' },
  { ...base, id: 'laptop/a2', name: 'codex · amber', kind: 'codex', accent: 'var(--agent-amber)', state: 'working', since: now - 20000 },
  { ...base, id: 'laptop/a3', name: 'shell · teal', kind: 'shell', accent: 'var(--agent-teal)', state: 'idle' },
  { ...base, id: 'build/a4', name: 'codex · slate', kind: 'codex', accent: 'var(--agent-slate)', state: 'working', machine: 'Build server', machineId: 'build', since: now - 20000 },
  { ...base, id: 'build/b1', name: 'claude-code · sky', kind: 'claude', accent: 'var(--agent-sky)', state: 'idle', workspace: '/w/portal', project: 'portal', projectId: 'id:portal', machine: 'Build server', machineId: 'build' },
  { ...base, id: 'build/b2', name: 'codex · rose', kind: 'codex', accent: 'var(--agent-rose)', state: 'finished', workspace: '/w/portal', project: 'portal', projectId: 'id:portal', machine: 'Build server', machineId: 'build',
    closed: true, interrupted: { resumable: true }, endedMs: now - 300000 },
  { ...base, id: 'laptop/c1', name: 'gemini · violet', kind: 'gemini', accent: 'var(--agent-violet)', state: 'finished', closed: true, endedMs: now - 600000 },
  { ...base, id: 'laptop/d1', name: 'shell · amber', kind: 'shell', accent: 'var(--agent-amber)', state: 'idle', workspace: '/w/old', project: 'old-site', projectId: 'id:old' },
  // Six more projects, so the list holds eight groups and more; two with long names.
  ...['billing', 'a-project-name-long-enough-to-be-cut-at-any-width', 'docs', 'mobile-app', 'infrastructure-and-deployment-scripts', 'search'].map((p, i) => (
    { ...base, id: 'laptop/p' + i, name: i === 1 ? 'claude-code · a-helper-with-a-very-long-name' : 'codex · sky', kind: i % 2 ? 'claude' : 'codex',
      accent: 'var(--agent-sky)', state: i % 3 ? 'idle' : 'working', workspace: '/w/' + p, project: p, projectId: 'id:' + p })),
];
const doing = { 'laptop/a1': 'wants to run a command', 'laptop/a2': 'Write the release notes', 'build/a4': 'Run the tests' };
const machines = [
  { id: 'laptop', name: 'Laptop', os: 'linux', online: true, agentsRunning: 3, lastSeenMs: now },
  { id: 'build', name: 'Build server', os: 'linux', online: true, agentsRunning: 2, lastSeenMs: now },
  { id: 'spare', name: 'Spare', os: 'linux', online: true, agentsRunning: 0, lastSeenMs: now },
];
const spread = new Map([['id:webshop', { machines: ['Laptop', 'Build server'], agents: 4, changing: 0 }]]);
const noop = () => {};
const params = new URLSearchParams(location.search);
const width = Number(params.get('w') ?? 288);
const by = params.get('by') ?? 'project';
const embedded = params.get('frame') !== 'old';
createRoot(document.getElementById('root')).render(
  h('div', { id: 'list', className: 'shell-side bg-surface-1 text-ink', style: { width: width + 'px', height: '720px', display: 'flex', flexDirection: 'column' } },
    h(Explorer, { embedded, by, onBy: noop, spread, fleet, machines, open: [], current: 'laptop/a2', projects: [], project: '', onProject: noop,
      onToggle: noop, onStart: noop, onCollapse: noop, onDismiss: noop, onResume: noop, doingOf: (a) => doing[a.id] })));
window.__ready = true;
`;
const server = await createServer({
  root: web, configFile: false, logLevel: 'error', server: { port: 0, host: '127.0.0.1' },
  plugins: [react(), tailwind(), {
    name: 'sidebar-groups-page',
    resolveId: (id) => (id === 'virtual:sidebar-groups' ? '\0virtual:sidebar-groups' : undefined),
    load: (id) => (id === '\0virtual:sidebar-groups' ? virtual : undefined),
    configureServer(s) {
      s.middlewares.use('/__sidebar-groups.html', async (req, res) => {
        const html = await s.transformIndexHtml('/__sidebar-groups.html', '<!doctype html><html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"></head><body><div id="root"></div><script type="module">import "virtual:sidebar-groups";</script></body></html>');
        res.setHeader('content-type', 'text/html'); res.end(html);
      });
    },
  }],
});
await server.listen();
const base = `http://127.0.0.1:${server.httpServer.address().port}/__sidebar-groups.html`;
const browser = await launch(pw, { executablePath: exe, args: ['--no-sandbox'] });
let failed = 0;
const check = (ok, what) => { if (!ok) { console.log(`FAIL ${what}`); failed++; } };
let checks = 0;
const net = watchNetwork(browser);
const tally = { count: () => failed, reset: (n) => { failed = n; } };

try {
  for (const frame of ['shell', 'old']) for (const scheme of ['dark', 'light']) {
    for (const by of ['machine', 'project', 'kind', 'state']) {
      for (const [width, more, flat] of [[220, false, false], [288, false, false], [390, false, false], [288, true, false], [288, false, true]]) {
        const label = `${engine} ${frame} ${scheme} by ${by} ${width} px${more ? ' more contrast' : ''}${flat ? ' flat' : ''}`;
        await net.part(label, async () => {
        const ctx = await browser.newContext({ viewport: { width: 1280, height: 800 }, colorScheme: scheme, contrast: more ? 'more' : 'no-preference' });
        const page = await ctx.newPage();
        await page.addInitScript((s) => {
          localStorage.setItem('agora.theme', s);
          // webshop pinned; old-site taken out of the list, so its agent is under Other agents.
          localStorage.setItem('agora.projects.v1', JSON.stringify({ 'agora-projects': 1, projects: {
            'id:webshop': { name: 'webshop', folders: [], pinned: true, at: 1 }, 'id:old': { removed: true, at: 2 } } }));
        }, scheme);
        await page.goto(`${base}?w=${width}&by=${by}&frame=${frame}`);
        await page.waitForFunction(() => window.__ready === true && document.querySelectorAll('[data-agent-row]').length > 0);
        await page.evaluate(() => document.fonts.ready);
        // The heads measure themselves in the frame after the font is in; what they draw then is what a person sees.
        await page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));
        // Classic draws the window flat, with lines: the attribute the theme store sets for it.
        if (flat) await page.evaluate(() => { document.documentElement.dataset.layout = 'flat'; });
        const m = await page.evaluate(() => {
          const nav = document.querySelector('nav');
          const cs = (el, part) => getComputedStyle(el, part);
          const cards = [...nav.querySelectorAll('section')].map((s) => {
            const head = s.firstElementChild;
            const r = s.getBoundingClientRect();
            return { label: s.getAttribute('aria-label') ?? s.dataset.group ?? s.dataset.machineId ?? '?', top: r.top, bottom: r.bottom,
              afterCard: s.previousElementSibling?.tagName === 'SECTION', headButton: !!head?.querySelector(':scope > button'),
              left: r.left, right: r.right, border: cs(s).borderTopWidth, borderColor: cs(s).borderTopColor, radius: parseFloat(cs(s).borderTopLeftRadius), bg: cs(s).backgroundColor,
              isGroup: s.classList.contains('ide-group'), tree: cs(s.querySelector(':scope > .ide-group__body') ?? s, '::before').borderInlineStartWidth || '',
              rows: s.querySelectorAll('.ide-group__body li:not([role=presentation])').length, step: (() => { const row = s.querySelector('[data-agent-row]'); return row && head ? row.getBoundingClientRect().left - head.getBoundingClientRect().left : undefined; })(), inTree: s.hasAttribute('data-group') || s.hasAttribute('data-machine-id'), headText: head?.textContent?.trim() ?? '', headWeight: head ? Number(cs(head).fontWeight) : 0,
              hasRows: !!s.querySelector('[data-agent-row]'), line: head ? `${cs(head).borderBottomWidth} ${cs(head).borderBottomColor}` : '' };
          });
          const sideBg = cs(document.getElementById('list')).backgroundColor;
          // A guide line is a border on the start side alone (a framed chip or card has it on every side).
          const guides = [...nav.querySelectorAll('*')].filter((el) => parseFloat(cs(el).borderInlineStartWidth) > 0 && parseFloat(cs(el).borderTopWidth) === 0)
            .map((el) => `${el.tagName.toLowerCase()}.${[...el.classList].join('.')}`);
          const outside = [...nav.querySelectorAll('[data-agent-row]')].filter((row) => {
            const card = row.closest('.ide-group'); if (!card) return true;
            const a = row.getBoundingClientRect(), b = card.getBoundingClientRect();
            return a.left < b.left - 0.5 || a.right > b.right + 0.5;
          }).map((row) => row.dataset.agentRow);
          const cur = nav.querySelector('[aria-current="true"]');
          const curCard = cur?.closest('.ide-group');
          return { cards, sideBg, guides, outside, curBg: cur ? cs(cur).backgroundColor : '', curCardBg: curCard ? cs(curCard).backgroundColor : '',
            over: nav.scrollWidth - nav.clientWidth, docOver: document.documentElement.scrollWidth - document.documentElement.clientWidth };
        });
        check(m.cards.length >= 3, `${label}: ${m.cards.length} groups`);
        if (by === 'project') check(m.cards.length >= 8, `${label}: ${m.cards.length} groups, eight or more`);
        const labels = m.cards.map((c) => c.label);
        if (frame === 'old' && by !== 'state') check(labels.includes('Needs you'), `${label}: the old frame's Needs you is a group (${labels.join(', ')})`);
        if (by === 'project') check(labels.includes('Other agents'), `${label}: Other agents is a group (${labels.join(', ')})`);
        if (by === 'machine') check(labels.includes('spare'), `${label}: a machine with no agent is a group (${labels.join(', ')})`);
        checks += 2;
        const clear = (c) => c === 'rgba(0, 0, 0, 0)' || c === 'transparent';
        for (const c of m.cards) {
          const framed = c.border === '1px' && !clear(c.borderColor);
          if (more) check(c.isGroup && framed, `${label} "${c.label}": with more contrast the group has its 1 px frame (${c.border} ${c.borderColor})`);
          else check(c.isGroup && !framed && (clear(c.bg) || c.bg === m.sideBg), `${label} "${c.label}": a block on the list's surface with no frame (${c.border} ${c.borderColor}, ${c.bg} vs ${m.sideBg})`);
          check(c.headText.length > 0 && c.headWeight >= 600, `${label} "${c.label}": its title "${c.headText.slice(0, 30)}" in a heavier weight (${c.headWeight})`);
          // Lines where the window has them (flat, more contrast); none in Nightfall, where the group's title and rows part by space alone.
          if (c.hasRows && (more || flat)) check(c.line.startsWith('1px') && !clear(c.line.slice(4)), `${label} "${c.label}": a hairline under its title (${c.line})`);
          else if (c.hasRows) check(c.line.startsWith('0px') || clear(c.line.replace(/^\S+ /, '')), `${label} "${c.label}": no line under its title in Nightfall (${c.line})`);
        }
        // Groups that follow one another (a Pinned or Recent heading between two keeps its own room).
        for (let i = 1; i < m.cards.length; i++) {
          if (!m.cards[i].afterCard) continue;
          const gap = m.cards[i].top - m.cards[i - 1].bottom;
          check(gap >= (frame === 'old' ? 12 : 6) && gap <= 24, `${label}: ${gap.toFixed(1)} px between "${m.cards[i - 1].label}" and "${m.cards[i].label}"`);
        }
        for (const c of m.cards) if (frame === 'shell' && c.inTree && c.hasRows) {
          check(c.tree === (c.rows > 1 ? '1px' : '0px') , `${label} "${c.label}": one line for more than one agent, none for one (${c.rows} rows, ${c.tree || 'none'})`);
          check(c.step >= 14 && c.step <= 24, `${label} "${c.label}": its rows stand ${c.step} px further in than its title`);
          checks += 2;
        }
        check(m.guides.length === 0, `${label}: start-side guide lines ${m.guides.join(', ')}`);
        check(m.outside.length === 0, `${label}: rows outside their group ${m.outside.join(', ')}`);
        check(!m.curBg || m.curBg !== m.sideBg, `${label}: the row in front (${m.curBg}) reads on the list (${m.sideBg})`);
        check(m.over <= 0 && m.docOver <= 0, `${label}: nothing scrolls sideways (${m.over}, ${m.docOver})`);
        checks += 4 + 2 * m.cards.length + Math.max(0, m.cards.length - 1);
        // The band's hover shows on its own surface.
        const head = page.locator('section .ide-group__head:has(> button)').first();
        const before = await head.evaluate((el) => getComputedStyle(el).backgroundColor);
        await head.hover();
        await page.waitForTimeout(250);
        const after = await head.evaluate((el) => getComputedStyle(el).backgroundColor);
        check(before !== after, `${label}: hovering a band changes its colour (${before} → ${after})`);
        // A band that is only a title (Needs you, Other agents) does not answer the pointer.
        const still = page.locator('section .ide-group__head:not(:has(> button))').first();
        if (await still.count()) {
          const b0 = await still.evaluate((el) => getComputedStyle(el).backgroundColor);
          await still.hover();
          await page.waitForTimeout(250);
          check(b0 === await still.evaluate((el) => getComputedStyle(el).backgroundColor), `${label}: a title-only band keeps its colour under the pointer`);
        }
        checks += 2;
        await page.mouse.move(1200, 790);
        await page.waitForTimeout(250);
        const name = `sidebar-groups-${engine === 'webkit' ? 'webkit-' : ''}${frame === 'old' ? 'old-' : ''}${by}-${scheme}.png`;
        if (shots && width === 288 && !more && !flat && (frame === 'shell' || by === 'project')) {
          await page.evaluate(() => { document.querySelector('nav').scrollTop = 0; });
          await page.locator('#list').screenshot({ path: join(shots, name) });
        }
        await ctx.close();
        }, tally);
      }
    }
  }
} finally {
  await browser.close();
  await server.close();
}
console.log(failed ? `${failed} of ${checks} failed` : `all ${checks} ok`);
process.exit(failed ? 1 : 0);
