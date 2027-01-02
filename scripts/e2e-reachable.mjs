// t-11613, the lasting guard (the maintainer, 2026-12-19: "every improvement must not break something"): every place, tab, settings
// section, right sidebar subject, key, menu and phone screen listed in scripts/reachable.json is opened in a real window, at desktop
// width, as a phone and on a touch tablet, and must show what its entry expects with no page error. A UI slice runs this before its push and adds
// what it adds to the list; an entry leaves the list only with the maintainer's OK.
// See browser-harness.mjs for prerequisites. REACH_ONLY=<id prefix> runs matching entries and their desktop project lookup if needed.
// --cold-own-words runs only discovered owners x EN/TR on an explicit production dist; --cold-own-words-shots adds 390px TR images in both themes for three owners.
// E2E_ENGINE=webkit runs the same list headlessly in WebKit. See docs/fordevs/for_macos_dev.md for the release check.
import { execFile, execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { createServer } from 'node:http';
import { mkdirSync, readdirSync, readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { collectPageErrors, root, startStack, takeTroubles } from './browser-harness.mjs';

const DOT_PNG = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==';
import { meshRelay } from './mesh-relay.mjs';
import { checkPluginTerminalLink } from './plugin-terminal-link.mjs';
import { goPlace, openProjectTab, pressAnswer } from './e2e-frame.mjs';
import { partRecovery } from './part-recovery.mjs';
import { showUpdatedNotice } from './update-notice-fixture.mjs';
import { machineTabsStay } from './machine-tabs-stay.mjs';
import { machineTabsNotch } from './machine-tabs-notch.mjs';
import { phoneShortNotices } from './phone-short-notices.mjs';
import { returnedMessage } from './returned-message.mjs';
import { machineAllState } from './machine-all-state.mjs';

const list = JSON.parse(readFileSync(join(root, 'scripts/reachable.json'), 'utf8'));
const only = process.env.REACH_ONLY ?? '';
// Dedicated option: no extra cold contexts are added to the normal reachable walk.
const coldWordShots = process.argv.includes('--cold-own-words-shots');
const coldWordsMode = process.argv.includes('--cold-own-words') || coldWordShots;
if (coldWordsMode && (only || process.env.AGORA_REMOTE_ORIGIN || !process.env.AGORA_TEST_BINARY || !process.env.AGORA_TEST_WEB)) {
  throw new Error('--cold-own-words requires a disposable local stack, explicit AGORA_TEST_BINARY/AGORA_TEST_WEB and no REACH_ONLY');
}
if (coldWordShots && !process.env.AGORA_SCREENSHOTS) throw new Error('--cold-own-words-shots requires AGORA_SCREENSHOTS');
// t-17180: only the desktop shell exposes the scratch project id. Resolve it before switching to a phone,
// even when a prefix skips the desktop rows that normally fill projectId.
const needsProject = only && [...list.phone, ...list.phoneRestart].some(row =>
  row.id.startsWith(only) && row.steps.some(step => step.hash?.includes('{project}')));
const projectLookup = needsProject ? list.desktop.find(row => row.id === 'project.address.overview') : undefined;
let failed = 0;
let passed = 0;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (ok) passed++; else failed++; };

// The added node can still be opening its local control socket after the harness's startup pause.
// Retry only the read. A second start could create a second agent.
async function waitForPeer(bin, peer, phase) {
  const end = Date.now() + 8000;
  let cause;
  while (Date.now() < end) {
    try {
      execFileSync(bin, ['agent', 'list'], { env: peer.env, stdio: 'pipe', timeout: Math.max(1, end - Date.now()) });
      return;
    } catch (error) {
      cause = error;
      await new Promise(resolve => setTimeout(resolve, 100));
    }
  }
  throw new Error(`restart-peer: agent list did not answer after ${phase}`, { cause });
}

// Match partWords.test.ts: a new part must have an explicit first-open fixture.
const COLD_SHARED_WORD_FILES = new Set(['cli.ftl', 'desktop.ftl', 'errors.ftl', 'main.ftl', 'notify.ftl', 'tui.ftl', 'web.ftl']);
const COLD_WORD_ROUTES = {
  'reach-proxy': { hash: '#/settings/sign-in', selector: '[data-reach-proxy]' },
  device: { hash: '#/device/device', selector: '.codebox' },
  office: { hash: '#/office', selector: '.office' },
  audit: { hash: '#/audit', selector: '#settings-audit' },
  'card-design': { hash: '#/device/appearance', selector: '.card-gallery' },
  'flow-setup': { selector: '[data-flow-setup]' },
  'agent-choice': { hash: '#/agents', selector: '[data-agent-choice-dialog]' },
};

// Dedicated production-only proof; normal reachable runs keep their existing fixtures and timing.
async function coldOwnWords(stack) {
  const owned = language => readdirSync(join(root, 'locales', language))
    .filter(file => !COLD_SHARED_WORD_FILES.has(file)).map(file => file.replace(/\.ftl$/, '')).sort();
  const COLD_WORD_FILES = owned('en');
  if (JSON.stringify(COLD_WORD_FILES) !== JSON.stringify(owned('tr'))) throw new Error('cold own-word EN/TR owner files differ');
  const missingRoutes = COLD_WORD_FILES.filter(file => !Object.hasOwn(COLD_WORD_ROUTES, file));
  if (missingRoutes.length) throw new Error(`cold own-word owners need first-open fixtures: ${missingRoutes.join(', ')}`);
  const began = performance.now(), deadline = began + 180_000;
  const left = () => {
    const remaining = Math.ceil(deadline - performance.now());
    if (remaining <= 0) throw new Error('cold-own-words exceeded its 180-second hang limit');
    return remaining;
  };
  const cli = args => new Promise((resolve, reject) => execFile(stack.bin, args,
    { env: stack.env, timeout: Math.min(8000, left()) }, (error, stdout) =>
      error ? reject(new Error(`cold fixture CLI failed (${args.slice(0, 2).join(' ')}): ${error.code ?? 'unknown'}`)) : resolve(stdout)));
  const files = ['web', 'errors', ...COLD_WORD_FILES];
  const messages = new Map(), sourceHashes = {};
  const parse = text => {
    const parts = text.replace(/^#[^\r\n]*/gm, '').replace(/\r\n/g, '\n').split(/^(-?[A-Za-z][\w-]*)[ \t]*=[ \t]*/m);
    return new Map(Array.from({ length: (parts.length - 1) / 2 }, (_, i) => [parts[i * 2 + 1], parts[i * 2 + 2].trim()]));
  };
  const keys = new Set();
  for (const language of ['en', 'tr']) for (const file of files) {
    const source = readFileSync(join(root, 'locales', language, file + '.ftl'), 'utf8');
    const entries = parse(source);
    messages.set(language + '/' + file, entries);
    sourceHashes[language + '/' + file] = createHash('sha256').update(source).digest('hex');
    if (COLD_WORD_FILES.includes(file)) for (const id of entries.keys()) keys.add(id);
  }
  // Both languages seed the guard, including a key absent from one language.
  // Include shared-message references too. The causal negative control removes a
  // part owner import from a private production build, then restores it for GREEN.
  for (let size = -1; size !== keys.size;) {
    size = keys.size;
    for (const entries of messages.values()) for (const [id, text] of entries) if (keys.has(id)) {
      for (const match of text.matchAll(/\{\s*(-?[A-Za-z][\w-]*)/g)) {
        if ([...messages.values()].some(table => table.has(match[1]))) keys.add(match[1]);
      }
    }
  }
  const label = (language, id) => {
    const value = messages.get(language + '/web').get(id);
    if (!value || /[\n{]/.test(value)) throw new Error(`expected a plain ${language} action label: ${id}`);
    return value;
  };
  const artifact = readFileSync(join(process.env.AGORA_TEST_WEB, 'index.html'), 'utf8');
  if (!/\/assets\/index-[\w-]+\.js/.test(artifact) || artifact.includes('/src/main.tsx')) throw new Error('cold-own-words requires a compiled production dist');
  const artifactHtmlSha256 = createHash('sha256').update(artifact).digest('hex');
  // One idle fake ACP agent makes the existing phone list menu and project visible.
  // No real agent/account is involved; the normal stack owns and stops the fixture.
  await cli(['agent', 'start', 'session-agent', '--cwd', stack.proj]);
  await goPlace(stack.page, 'Projects');
  const projectRow = stack.page.locator('[data-board-projects] [data-shell-project]').first();
  await projectRow.waitFor({ timeout: Math.min(8000, left()) });
  const projectId = await projectRow.getAttribute('data-shell-project');
  if (!projectId) throw new Error('cold fixture project missing');
  const browser = stack.page.context().browser();
  await stack.page.close();
  // Leave the picker last: its table preference must not influence other owner cases.
  const orderedFiles = [...COLD_WORD_FILES.filter(file => file !== 'agent-choice'), ...COLD_WORD_FILES.filter(file => file === 'agent-choice')];
  const variants = orderedFiles.flatMap(file => ['en', 'tr'].map(language => ({ file, language, width: 1440, theme: 'dark', shot: false })));
  if (coldWordShots) for (const file of ['device', 'office', 'card-design']) for (const theme of ['dark', 'light']) {
    variants.push({ file, language: 'tr', width: 390, theme, shot: true });
  }
  const routeHash = file => file === 'flow-setup' ? `#/projects/${encodeURIComponent(projectId)}/flow` : COLD_WORD_ROUTES[file].hash;
  const observations = [];
  for (const variant of variants) {
    left();
    const started = performance.now();
    const context = await browser.newContext({ ignoreHTTPSErrors: true, viewport: { width: variant.width, height: variant.width === 390 ? 844 : 900 }, locale: variant.language, colorScheme: variant.theme, hasTouch: variant.width === 390 });
    const pageErrors = [], assets = new Set();
    try {
      await context.addInitScript(({ language, theme, ids }) => {
        try { localStorage.setItem('ui.language', language); localStorage.setItem('agora.theme', theme); } catch { /* about:blank has no store */ }
        const known = new Set(ids), found = new Set();
        window.__coldRawWords = [];
        const scan = () => {
          if (!document.body) return;
          const texts = [document.body.innerText];
          for (const el of document.querySelectorAll('[aria-label],[title],[placeholder],[alt]')) {
            if (!el.getClientRects().length || getComputedStyle(el).visibility === 'hidden') continue;
            for (const attr of ['aria-label', 'title', 'placeholder', 'alt']) texts.push(el.getAttribute(attr) ?? '');
          }
          for (const text of texts) for (const token of text.match(/[A-Za-z0-9_-]+/g) ?? []) {
            if (known.has(token) && !found.has(token)) { found.add(token); window.__coldRawWords.push(token); }
          }
        };
        const observer = new MutationObserver(scan);
        observer.observe(document, { subtree: true, childList: true, characterData: true, attributes: true, attributeFilter: ['aria-label', 'title', 'placeholder', 'alt'] });
        window.__finishColdWords = () => { scan(); observer.disconnect(); return [...window.__coldRawWords]; };
      }, { language: variant.language, theme: variant.theme, ids: [...keys] });
      const page = await context.newPage();
      page.setDefaultTimeout(Math.min(8000, left()));
      collectPageErrors(page, pageErrors, process.env.E2E_ENGINE === 'webkit');
      page.on('request', request => { const url = new URL(request.url()); if (/\/assets\/.*\.js$/.test(url.pathname)) assets.add(url.pathname); });
      const hash = variant.file === 'card-design' && variant.width === 390 ? '#/agents' : routeHash(variant.file);
      const firstHash = variant.file === 'flow-setup' ? '#/device/device' : hash;
      await page.goto(stack.origin + '/' + firstHash, { timeout: Math.min(8000, left()) });
      await page.locator('.signin__form').waitFor({ timeout: Math.min(8000, left()) });
      const login = await cli(['hub', 'login', '--hub-dir', stack.hubDir]);
      const code = /app: (\S+) \(/.exec(login)?.[1];
      if (!code) throw new Error('cold fixture did not issue a sign-in code');
      const codeField = page.locator('.signin__form input');
      let held = false;
      for (let attempt = 0; attempt < 4 && !held; attempt++) {
        left();
        await codeField.fill(code);
        await page.waitForTimeout(100);
        held = await codeField.inputValue() === code;
      }
      if (!held) throw new Error('cold sign-in field did not retain its fixture code');
      await page.locator('.signin__form button[type=submit]').click();
      await page.locator('.signin__form').waitFor({ state: 'hidden', timeout: Math.min(8000, left()) });
      await page.waitForFunction(language => document.documentElement.lang === language, variant.language, { timeout: Math.min(8000, left()) });
      if (variant.file === 'flow-setup') {
        // The flow's existing owner gate needs a trusted signing device. Trust only
        // this disposable fixture browser; its flow words have not been opened yet.
        const codebox = page.locator('.codebox');
        await codebox.waitFor({ timeout: Math.min(8000, left()) });
        const trust = (await codebox.innerText()).trim().split(/\s+/);
        if (!trust[3] || !trust[4]) throw new Error('cold fixture trust code missing');
        await cli(['node', 'trust', trust[3], trust[4]]);
      }
      // A canonical route redirect is fine; change only the hash, never reload away
      // the observer's first-DOM history or warm this owner in a prior document.
      if (new URL(page.url()).hash !== hash) await page.evaluate(value => { location.hash = value; }, hash);
      if (variant.file === 'card-design') {
        if (variant.width === 390) {
          await page.locator('[data-list-view-menu] button').first().click();
          await page.locator(`[role=menuitem][data-label=${JSON.stringify(label(variant.language, 'list-view-designs'))}]`).click();
        } else await page.locator('[data-settings-cards]').click();
      }
      if (variant.file === 'agent-choice') {
        await page.locator('[data-list-view-menu] button').first().click();
        await page.locator(`[role=menuitemradio][data-label=${JSON.stringify(label(variant.language, 'list-view-table'))}]`).click();
        await page.locator('[data-agent-row][data-view=table]').first().click({ button: 'right' });
        await page.locator(`[role=menuitem][data-label=${JSON.stringify(label(variant.language, 'agent-look-choose'))}]`).click();
      }
      if (variant.file === 'flow-setup') await page.locator('main [data-flow-setup-open]').click();
      await page.locator(COLD_WORD_ROUTES[variant.file].selector).first().waitFor({ timeout: Math.min(8000, left()) });
      await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
      const rawKeys = await page.evaluate(() => window.__finishColdWords());
      if (rawKeys.length || pageErrors.length) throw new Error(`cold ${variant.file}/${variant.language}: ${JSON.stringify({ rawKeys, pageErrors })}`);
      if (!assets.size) throw new Error('cold context fetched no compiled JavaScript');
      if (variant.shot) {
        mkdirSync(process.env.AGORA_SCREENSHOTS, { recursive: true });
        await page.screenshot({ path: join(process.env.AGORA_SCREENSHOTS, `cold-${variant.file}-${variant.language}-${variant.theme}-${variant.width}.png`), fullPage: true });
      }
      observations.push({ ...variant, milliseconds: Math.round(performance.now() - started), rawKeys, pageErrors, assets: [...assets] });
      check(true, `cold ${variant.file} ${variant.language} ${variant.width} ${variant.theme}: first DOM through two frames, no raw keys`);
    } finally { await context.close(); }
  }
  const milliseconds = Math.round(performance.now() - began);
  if (milliseconds > 180_000) throw new Error(`cold-own-words took ${milliseconds} ms, hang limit 180000`);
  console.log(JSON.stringify({ kind: 'T19292-COLD-V2', artifactHtmlSha256, sourceHashes, unionAndReferencedKeys: keys.size, cases: observations, blockMilliseconds: milliseconds, hangLimitMilliseconds: 180_000 }));
}

let stack;
try {
  // A terminal agent whose kind takes images (ADR-0199): the phone's Send an image is reached on its screen. And a chat agent whose kind
  // says `acp` (the fake ACP agent beside the agora the harness runs): its composer's Add images is reached on its screen (step 2b).
  const fake = join(dirname(process.env.AGORA_TEST_BINARY ?? process.env.AGORA_PERF_BIN ?? join(root, 'target/debug/agora')), `agora-fake-agent${process.platform === 'win32' ? '.exe' : ''}`);
  // Use the runtime running this walk. A missing sh hides the two terminal kinds on Windows
  // and makes the seed jobs end before they can write any output.
  const idle = [process.execPath, '-e', 'setTimeout(() => {}, 600000)'];
  // ADR-0197 (t-12005): the owner turned jobs on (uncapped: the rows are about the window, not this machine's memory caps), so a
  // machine's Jobs, a job's Output and an agent's jobs line can be reached.
  stack = await startStack({ ...(coldWordsMode ? { web: process.env.AGORA_TEST_WEB } : {}), groupBy: 'project', meshRelay: true, nodePolicy: 'jobs = on\njobs.uncapped = on\n', manifests: {
    // A scratch terminal kind that accepts a private system prompt. The draft check never starts it.
    'prompt.toml': `kind = "prompt-agent"\ndisplay_name = "Prompt agent"\nversion = "1"\nmin_engine = 47\n[process]\nlaunch = ${JSON.stringify(idle)}\n[resume]\nargv = ${JSON.stringify([...idle, '{session_id}'])}\n[sessions]\nglob = "{home}/scratch/*.jsonl"\nid = "sessionId"\ncwd = "cwd"\nlaunch_args = true\nappend_system_prompt = true\n`,
    'pasting.toml': `kind = "pasting-agent"\ndisplay_name = "Pasting agent"\nversion = "1"\nmin_engine = 47\n[process]\nlaunch = ${JSON.stringify(idle)}\n[paste]\nimage = "path"\n`,
    'last-output.toml': `kind = "last-output"\ndisplay_name = "Last output"\nversion = "1"\nmin_engine = 47\n[process]\nlaunch = ${JSON.stringify([fake, '--script', join(root, 'crates/agora-fake-agent/fixtures/working-blocked-idle.toml')])}\n`,
    'session.toml': `kind = "session-agent"\ndisplay_name = "Session agent"\nversion = "1"\nmin_engine = 47\n[structured]\nacp = { argv = ${JSON.stringify([fake, '--acp', '--start-bypass'])} }\n`,
    'imaging.toml': `kind = "imaging-agent"\ndisplay_name = "Imaging agent"\nversion = "1"\nmin_engine = 47\n[structured]\nacp = { argv = ${JSON.stringify([fake, '--acp'])} }\n[paste]\nimage = "acp"\n[[launch.setting]]\nid = "effort"\nlabel = "setting-effort"\nargs = ["--effort", "{value}"]\nvalues = ["low", "high"]\n`,
  } });
  if (coldWordsMode) {
    await coldOwnWords(stack);
  } else {
  const { origin, errors, proj, run } = stack;
  let { page } = stack;
  const desktop = page.context();
  page.setDefaultTimeout(8000);
  let projectId;
  let machineId, ended;
  let tabletPeer;
  const demoQuery = 'demo-machines&demo-renamed&demo-restart&demo-update&demo-everything&demo-release=ready';
  const step = async (s) => {
    if (s.demoPanes) {
      // Only the signed-out sample. Put the window just below or at the cap, with a1 still to open.
      const query = new URL(page.url()).searchParams;
      if (![24, 32].includes(s.demoPanes) || !(query.has('demo-machines') || query.has('demo-mailbox'))) throw new Error('expected sample window');
      // A window saves its layout a moment after it was drawn, also one that the row before just opened: that save would put its own
      // panes back over these. So the window is left first, for a file of the same address (t-18035).
      await page.goto(`${origin}/icon.svg`);
      await page.evaluate(count => {
        const children = Array.from({ length: count }, (_, i) => ({ type: 'pane', panel: 'agent', id: 'p' + i, bind: { agent: 'a' + (i % 7 + 2) } }));
        localStorage.setItem('agora.workspace.v1', JSON.stringify({ version: 1, touched: true, focus: 'p0', layout: { version: 1, root: { type: 'tabs', children, active: 0 } } }));
        localStorage.setItem('agora.shell.place', 'agents');
      }, s.demoPanes);
      await page.goto(`${origin}/?demo-mailbox&panes=${s.demoPanes}#/demo`);
      await page.reload();
      await page.locator(`[data-pane-count]:text-is('${s.demoPanes}/32')`).first().waitFor();
    } else if (s.demoNeeds) {
      // Only this signed-out phone sees the extra requests. No answer is made.
      await page.route('**/assets/fixtures-*.js', route => {
        const original = JSON.stringify(route.request().url() + '?original');
        return route.fulfill({ contentType: 'text/javascript', body: `
          export * from ${original};
          import { demoApprovals } from ${original};
          for (let i = 2; i <= 5; i++) demoApprovals.push({ ...demoApprovals[0], id: 'demo/' + i, localId: String(i) });
        ` });
      }, { times: 1 });
      await page.goto(`${origin}/?demo-needs#/demo`);
    } else if (s.demoActivity) {
      await page.goto(`${origin}/?demo-activity#/demo`);
      await page.locator('[data-phone-tab=agents]').waitFor();
    } else if (s.demoRelease) {
      // The signed-out sample window, whose hub knows of a newer version.
      await page.goto(`${origin}/?demo-machines&demo-release=available#/demo`);
      await page.locator('nav.shell-bar').waitFor();
      // Its two controls are in sight as they are drawn, nothing scrolled: in a narrow window, with large text, and over the Office filling the window.
      const failures = [];
      for (const [width, lang, percent] of [[1440, 'en', 100], [1024, 'tr', 100], [768, 'tr', 150], [700, 'tr', 150]]) {
        const context = await page.context().browser().newContext({ ignoreHTTPSErrors: true, viewport: { width, height: 800 } });
        try {
          await context.addInitScript((l) => localStorage.setItem('ui.language', l), lang);
          const probe = await context.newPage();
          collectPageErrors(probe, errors);
          await probe.goto(`${origin}/?demo-machines&demo-release=available#/demo`);
          await probe.locator('[data-region=status-line] [data-release-toast]').waitFor({ timeout: 15000 });
          await probe.evaluate(async (size) => { document.documentElement.style.fontSize = `${size}%`; await document.fonts.ready; }, percent);
          for (const full of [false, true]) {
            if (full) await probe.evaluate(() => { const office = document.createElement('div'); office.className = 'map-window'; document.querySelector('.shell main').append(office); });
            const seen = await probe.locator('[data-release-toast] :is(a, button)').evaluateAll((controls) => controls.map((el) => {
              const r = el.getBoundingClientRect(), hit = (x, y) => el.contains(document.elementFromPoint(x, y));
              const inside = r.left >= 0 && r.top >= 0 && r.right <= innerWidth + 1 && r.bottom <= innerHeight + 1;
              return { words: el.textContent, size: [Math.round(r.width), Math.round(r.height)], ok: inside && r.width >= 24 && r.height >= 23.5 && el.scrollWidth <= el.clientWidth + 1
                && hit(r.x + 2, r.y + r.height / 2) && hit(r.right - 2, r.y + r.height / 2) && hit(r.x + r.width / 2, r.y + r.height / 2) };
            }));
            if (seen.length !== 2 || seen.some((x) => !x.ok)) failures.push(`${width} ${lang} ${percent} %${full ? ', Office filling the window' : ''}: ${JSON.stringify(seen)}`);
          }
        } finally { await context.close(); }
      }
      if (failures.length) throw new Error(failures.join('; '));
    } else if (s.demoPage) {
      if (!['window', 'gallery'].includes(s.demoPage)) throw new Error('unknown machine demo page');
      const hash = s.demoPage === 'gallery' ? '#/gallery' : '#/demo';
      // The gallery is prepared at window boot. Enter it as its own address, not inside the demo's in-memory navigation.
      if (s.resetDemo || new URL(page.url()).hash !== hash || !new URL(page.url()).searchParams.has('demo-machines')) {
        await page.goto(`${origin}/?${demoQuery}&reachable-machine-page=${s.demoPage}${hash}`);
        // Navigating to the same fragment may preserve the document and local disclosure state.
        if (s.resetDemo) await page.reload();
        if (s.demoPage === 'gallery') await page.locator('[data-machines]').first().waitFor();
        else await page.locator('nav.shell-bar').waitFor();
      }
    } else if (s.hash !== undefined) {
      if (s.hash.includes('{project}') && !projectId) {
        await goPlace(page, 'Projects');
        projectId = await page.locator('[data-board-projects] [data-shell-project]').first().getAttribute('data-shell-project');
        if (!projectId) throw new Error('The scratch project is missing');
      }
      // S7c: `{machine}` is the first machine the phone's Machines page lists (its Manage link names it).
      if (s.hash.includes('{machine}') && !machineId) {
        await page.evaluate(() => { window.location.hash = '#/machines'; });
        const href = await page.locator('.machine-card__actions a[href^="#/machines/"]').first().getAttribute('href');
        machineId = href ? decodeURIComponent(href.slice('#/machines/'.length)) : undefined;
        if (!machineId) throw new Error('The scratch machine is missing');
      }
      let hash = projectId ? s.hash.replace('{project}', encodeURIComponent(projectId)) : s.hash;
      if (ended) hash = hash.replace('{ended}', encodeURIComponent('laptop/' + ended));
      if (machineId) hash = hash.replace('{machine}', encodeURIComponent(machineId));
      // place.map.3d remembers Office. Start the flat map directly so software WebGL cannot delay this separate check.
      if (s.flatMap) await page.evaluate(() => localStorage.setItem('agora.map.view', 'map'));
      await page.evaluate((h) => { window.location.hash = h; }, hash);
      if (s.reloadAfterExit) {
        await page.locator('[data-ended-actions]').waitFor({ state: 'attached' });
        await page.reload();
      }
    } else if (s.place) await goPlace(page, s.place);
    // What a person sees, not what takes a press: under a modal window the page takes none, so a click goes through to one hidden behind it.
    else if (s.onTop) return page.locator(s.onTop).evaluate((el) => {
      const all = document.head.appendChild(document.createElement('style')); all.textContent = '* { pointer-events: auto !important; }';
      const r = el.getBoundingClientRect(); const over = [0.1, 0.5, 0.9].flatMap((x) => [0.1, 0.5, 0.9].map((y) => document.elementFromPoint(r.x + r.width * x, r.y + r.height * y))).find((e) => !el.contains(e));
      all.remove(); if (over !== undefined) throw new Error(`it lies under ${over?.outerHTML.slice(0, 120) ?? 'the edge of the window'}`);
    });
    else if (s.waitFor) return page.locator(s.waitFor).waitFor({ state: 'visible', ...(s.wait ? { timeout: s.wait } : {}) });
    else if (s.hover) {
      await page.mouse.move(0, 0);
      await page.locator(s.hover).locator('visible=true').first().hover();
    }
    else if (s.dragText) {
      const box = await page.locator(s.dragText).locator('visible=true').first().boundingBox();
      if (!box || box.width < 5) throw new Error('Missing selectable text');
      await page.mouse.move(box.x + 1, box.y + box.height / 2);
      await page.mouse.down();
      try { await page.mouse.move(box.x + box.width - 1, box.y + box.height / 2, { steps: 12 }); }
      finally { await page.mouse.up(); }
      if (!await page.evaluate(() => window.getSelection()?.toString().trim())) throw new Error('No text was selected');
    }
    else if (s.narrowMachineProjects || s.machineProjectMore) {
      const viewport = page.viewportSize();
      const sidebar = page.locator('[data-sidebar-switch]').locator('visible=true').first();
      const reopen = await sidebar.getAttribute('aria-pressed') === 'true';
      try {
        if (reopen) await sidebar.click();
        if (s.narrowMachineProjects) await page.setViewportSize({ width: 1100, height: 900 });
        const row = page.locator('[data-machine-health-row=laptop]');
        if (s.narrowMachineProjects) {
          if (await row.locator('.machine-list__projects').isVisible()) throw new Error('Narrow project summary was expected to fold');
          await row.locator('.machine-list__chevron').click();
        } else await row.locator('.machine-list__projects button').click();
        const projects = row.locator('[data-machine-inline] .machine-list__all-projects');
        await projects.waitFor(); await projects.scrollIntoViewIfNeeded();
        if (await projects.locator('.machine-list__project').count() < 3) throw new Error('Not all sample projects reached the inline detail');
      } finally {
        if (viewport) await page.setViewportSize(viewport);
        if (reopen) await sidebar.click();
      }
    }
    else if (s.machineAllState) await machineAllState({ page, origin, collectPageErrors, errors, mode: s.machineAllState });
    else if (s.returnedMessage) await returnedMessage({ page, agent: s.returnedMessage });
    else if (s.phoneShortNotices) await phoneShortNotices({ page, origin, collectPageErrors, errors });
    else if (s.machineTabsStay) {
      await machineTabsStay({ page, origin, collectPageErrors, errors });
      await machineTabsNotch({ page, origin, collectPageErrors, errors });
    }
    else if (s.machineFleetNarrow) {
      // Separate signed-in contexts preserve the caller's language, width and screen. The same guard runs under both engines.
      const browser = page.context().browser();
      const storageState = await page.context().storageState();
      const failures = [];
      const addresses = [['plans', '#/machines/plans'], ['jobs', '#/machines?view=jobs'], ['updates', '#/machines?view=updates']];
      for (const width of [320, 390]) for (const theme of ['dark', 'light']) {
        const context = await browser.newContext({ ignoreHTTPSErrors: true, viewport: { width, height: width === 320 ? 640 : 844 },
          hasTouch: true, isMobile: true, colorScheme: theme, storageState });
        try {
          await context.addInitScript(theme => { localStorage.setItem('ui.language', 'tr'); localStorage.setItem('agora.theme', theme); }, theme);
          const probe = await context.newPage();
          collectPageErrors(probe, errors);
          for (const [tab, hash] of addresses) {
            try {
              await probe.goto(`${origin}/${hash}`);
              const selected = probe.locator(`[data-machine-fleet-tab=${tab}][aria-current=page]`);
              await selected.waitFor({ timeout: 15000 });
              await probe.reload();
              await selected.waitFor({ timeout: 15000 });
              await probe.evaluate(() => document.fonts.ready);
              await probe.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
              const geometry = await selected.evaluate(el => {
                const r = el.getBoundingClientRect(), box = el.closest('nav').getBoundingClientRect();
                return { inner: innerWidth, scroll: document.documentElement.scrollWidth, visible: r.left >= box.left - 1 && r.right <= box.right + 1 };
              });
              if (geometry.inner !== width || geometry.scroll > width || !geometry.visible) failures.push(`${width} ${theme} ${tab} after reload: ${JSON.stringify(geometry)}`);
              if (tab === 'jobs') {
                const ended = probe.locator('[data-fleet-jobs-ended]');
                await probe.evaluate(() => {
                  delete window.__machineFleetEndedTouch;
                  window.addEventListener('touchstart', event => {
                    const point = event.touches[0] ?? event.changedTouches[0];
                    if (point) window.__machineFleetEndedTouch = { x: point.clientX, y: point.clientY };
                  }, { once: true, capture: true, passive: true });
                });
                await ended.tap({ timeout: 8000 });
                try {
                  await probe.waitForFunction(() => document.querySelector('[data-fleet-jobs-ended]')?.getAttribute('aria-expanded') === 'true', undefined, { timeout: 1500 });
                } catch {
                  const touch = await ended.evaluate(element => {
                    const point = window.__machineFleetEndedTouch, hit = point && document.elementFromPoint(point.x, point.y);
                    return { point, button: element.getBoundingClientRect().toJSON(), expanded: element.getAttribute('aria-expanded'),
                      atPoint: hit ? { tag: hit.tagName, id: hit.id, class: hit.getAttribute('class') } : null };
                  });
                  failures.push(`${width} ${theme}: Ended did not open after one touch: ${JSON.stringify(touch)}`);
                  continue;
                }
                await probe.locator('[data-fleet-jobs] .machine-jobs__note').first().waitFor({ timeout: 15000 });
                const notes = await probe.locator('[data-fleet-jobs] .machine-jobs__note').evaluateAll(nodes => nodes.map(el => {
                  const r = el.getBoundingClientRect(), box = el.closest('.machine-jobs__list').getBoundingClientRect(), row = el.closest('[data-job]').getBoundingClientRect();
                  return { text: el.textContent, fits: r.left >= box.left - 1 && r.right <= box.right + 1 && r.left >= row.left - 1 && r.right <= row.right + 1 };
                }));
                if (!notes.some(n => n.text.includes('cekirdek_olcumu_'.repeat(8))) || notes.some(n => !n.fits)) failures.push(`${width} ${theme}: long job note escapes its card`);
              }
            } catch (error) { failures.push(`${width} ${theme} ${tab}: ${error.message}`); }
          }
        } finally { await context.close(); }
      }
      const context = await browser.newContext({ ignoreHTTPSErrors: true, viewport: { width: 1440, height: 900 }, storageState });
      try {
        const probe = await context.newPage();
        collectPageErrors(probe, errors);
        await probe.goto(`${origin}/#/machines?view=jobs`);
        await probe.locator('[data-fleet-jobs-ended]').waitFor({ timeout: 15000 });
        await probe.evaluate(() => document.fonts.ready);
        const offset = await probe.locator('[data-fleet-jobs-ended] .kit-group__label').evaluate(el => {
          const text = document.createRange(); text.selectNodeContents(el);
          return Math.abs(text.getBoundingClientRect().left - document.querySelector('#fleet-jobs-running').getBoundingClientRect().left);
        });
        if (offset > 1) failures.push(`1440: Ended label is ${offset}px away from the Running heading's start`);
      } finally { await context.close(); }
      if (failures.length) throw new Error(failures.join('; '));
    }
    else if (s.machineColumns) {
      await page.locator('main [data-machine-list] .machine-list__columns').waitFor();
      await page.evaluate(() => {
        const fields = ['identity', 'agents', 'projects', 'figures', 'actions'];
        const headers = [...document.querySelector('.machine-list__columns').children];
        for (const [i, field] of fields.entries()) {
          const header = headers[i];
          if (getComputedStyle(header).display === 'none') continue;
          for (const id of ['laptop', 'winpc']) {
            const cell = document.querySelector(`[data-machine-health-row="${id}"] .machine-list__${field}`);
            if (!cell || !cell.getBoundingClientRect().width) throw new Error(`Missing ${id} ${field}`);
            if (Math.abs(header.getBoundingClientRect().x - cell.getBoundingClientRect().x) > .5) throw new Error(`Unaligned ${id} ${field}`);
          }
        }
      });
    }
    else if (s.click) {
      await page.locator(s.click).locator('visible=true').first().click();
      // Start reads the prompt list once. Stay in Settings until the new prompt has been published.
      if (s.click === '#settings-shared button[type=submit]') {
        await page.locator('#settings-shared .set-item__name').getByText('draft-check', { exact: true }).waitFor();
      }
    }
    else if (s.follow) {
      const link = page.locator(s.follow).locator('visible=true').first();
      const href = await link.getAttribute('href');
      if (!href?.startsWith('#/')) throw new Error('follow needs a window address');
      await link.click();
      await page.waitForURL(url => url.hash === href);
    }
    // The isolated demo records Copy without touching the person's operating-system clipboard.
    else if (s.copied !== undefined) await page.waitForFunction(text => window.__reachableCopy === text, s.copied);
    // A button that answers takes no press within a moment of its coming (AnswerButton.tsx).
    else if (s.answer) await pressAnswer(page.locator(s.answer).locator('visible=true').first());
    else if (s.rightClick) await page.locator(s.rightClick).locator('visible=true').first().click({ button: 'right' });
    // An option of a list, by its value. One the list does not offer fails the row.
    else if (s.pick) await page.locator(s.pick).locator('visible=true').first().selectOption(s.value);
    // A small icon may have a larger target. Count only the part a finger can actually reach, after clipping.
    else if (s.tapTarget) {
      const minimum = s.minTarget ?? 44;
      if (minimum !== 24 && minimum !== 44) throw new Error('target minimum must be 24 (fine pointer) or 44 (coarse pointer)');
      const button = page.locator(s.tapTarget).first();
      await button.scrollIntoViewIfNeeded();
      const [width, height] = await button.evaluate((el) => {
        const r = el.getBoundingClientRect();
        const hit = (x, y) => el.contains(document.elementFromPoint(r.x + r.width / 2 + x, r.y + r.height / 2 + y));
        const reach = (dx, dy) => {
          let n = 0;
          while (n < 44 && hit((n + 1) * dx, (n + 1) * dy)) n++;
          return n;
        };
        return hit(0, 0) ? [1 + reach(-1, 0) + reach(1, 0), 1 + reach(0, -1) + reach(0, 1)] : [0, 0];
      });
      if (width < minimum || height < minimum) throw new Error(`${s.tapTarget} takes ${width}×${height} px, expected at least ${minimum}×${minimum}`);
      // What the button lies on keeps two thirds of itself for its own tap.
      if (s.spares) {
        const taken = await page.locator(s.spares).first().evaluate((el, target) => {
          const r = el.getBoundingClientRect();
          let n = 0;
          for (let x = 0.5; x < 20; x++) for (let y = 0.5; y < 20; y++) if (document.elementFromPoint(r.x + r.width * x / 20, r.y + r.height * y / 20)?.closest(target)) n++;
          return n / 400;
        }, s.tapTarget);
        if (taken > 1 / 3) throw new Error(`${s.tapTarget} takes ${Math.round(taken * 100)} % of ${s.spares}`);
      }
      if (!s.measureOnly) await button.tap();
    }
    // A tab or toggle that is already chosen is left alone, so a second click does not close it.
    else if (s.select) {
      const el = page.locator(s.select).locator('visible=true').first();
      const detailsOpen = await el.evaluate(el => el.tagName === 'SUMMARY' && el.parentElement?.open === true);
      if (!detailsOpen && (await el.getAttribute('aria-selected')) !== 'true' && (await el.getAttribute('aria-current')) !== 'page') await el.click();
    }
    else if (s.startStandby) {
      // Only after the owner has allowed the scratch machine to take over. No login service is installed.
      await page.locator('#machine-tablet-peer [data-take-over]').waitFor();
      tabletPeer.startStandby();
    }
    else if (s.previewNote) {
      // A cooperating page on the local scratch node, using the same inspector as the standalone selection test.
      const sdk = new Map(['inspector.mjs', 'element.mjs', 'protocol.mjs'].map(name =>
        ['/' + name, readFileSync(join(root, 'packages/preview-inspector', name))]));
      const fixture = createServer((req, res) => {
        if (sdk.has(req.url)) {
          res.writeHead(200, { 'content-type': 'text/javascript' });
          res.end(sdk.get(req.url));
          return;
        }
        res.writeHead(200, { 'content-type': 'text/html' });
        res.end(`<button>Example</button><script type="module">import { installPreviewInspector } from '/inspector.mjs';
          installPreviewInspector({ parentOrigin: ${JSON.stringify(origin)} })</script>`);
      });
      await new Promise((resolve, reject) => fixture.once('error', reject).listen(0, '127.0.0.1', resolve));
      try {
        await page.locator('.preview-manual > summary').click();
        await page.locator('.preview-open').getByRole('textbox', { name: 'Port' }).fill(String(fixture.address().port));
        await page.locator('.preview-open button[type=submit]').click();
        await page.getByRole('button', { name: 'Select an element' }).click();
        await page.getByText('Pick an element in the preview.', { exact: false }).waitFor();
        await page.frameLocator('iframe.preview-frame').getByRole('button', { name: 'Example' }).click();
      } finally { fixture.close(); }
    }
    else if (s.pluginLink) {
      const browser = page.context().browser();
      await checkPluginTerminalLink(browser, origin, browser.browserType().name(), (ok, what) => {
        if (!ok) throw new Error(what);
      });
    }
    else if (s.focus) await page.locator(s.focus).focus();
    else if (s.key) await page.keyboard.press(s.key);
    // A file picker opened from a button gets one 1x1 PNG by default; `fill` puts words in a text box.
    else if (s.chooseImage) {
      const [chooser] = await Promise.all([page.waitForEvent('filechooser', { timeout: 10000 }), page.locator(s.chooseImage).locator('visible=true').first().click()]);
      const images = page.locator('form [data-composer-image]:visible');
      const before = await images.count();
      await chooser.setFiles(Array.from({ length: s.count ?? 1 }, (_, i) => ({
        name: i ? `dot-${i}.png` : 'dot.png', mimeType: 'image/png', buffer: Buffer.from(DOT_PNG, 'base64'),
      })));
      // The chooser returns before the composer prepares the image. Seven files test the rejection instead.
      if ((s.count ?? 1) <= 6) await images.nth(before + (s.count ?? 1) - 1).waitFor();
    }
    // The open project taken off the person's list, as another window does it: the mark is in this browser's copy when it loads (F518664).
    else if (s.projectOffList) {
      const href = await page.locator('[data-phone-board] a[data-project-view="overview"]').getAttribute('href');
      await page.evaluate((id) => localStorage.setItem('agora.projects.v1', JSON.stringify({ 'agora-projects': 1, projects: { [id]: { removed: true, at: Date.now() } } })),
        decodeURIComponent(href.slice('#/projects/'.length)));
      await page.reload();
    }
    else if (s.prompt !== undefined) await page.locator('[data-start-column=how] select:has(option[value=draft-check])').selectOption(s.prompt);
    // Exercise the same stale-bundle path as a missing stylesheet, without replacing the hub.
    else if (s.renameInOtherWindow) {
      const row = '[data-agent-row="laptop/agent-1"]';
      await page.locator(row).first().waitFor();
      const other = await page.context().newPage();
      try {
        await other.goto(origin + '/#/agents');
        await other.locator(row).first().press('F2');
        const field = other.locator('[data-agent-naming="laptop/agent-1"] input').first();
        await field.fill(s.renameInOtherWindow);
        await field.press('Enter');
        await page.locator(row + ' [data-agent-name]').filter({ hasText: s.renameInOtherWindow }).first().waitFor();
      } finally { await other.close(); }
    }
    else if (s.interruptedPost) {
      await page.evaluate(() => {
        const key = 'agora.reloadDrafts.v1';
        const drafts = JSON.parse(sessionStorage.getItem(key) ?? '{}');
        drafts['team-check:chat:fixture'] = { to: 'sample\n', body: 'Check the plan', left: true };
        sessionStorage.setItem(key, JSON.stringify(drafts));
      });
      await page.reload();
    }
    else if (s.phonePauseDemo) await page.goto(`${origin}/?demo-pause=waiting#/demo`);
    else if (s.phoneFlowDemo) await page.goto(`${origin}/?demo-flow=phone#/demo`);
    else if (s.back) await page.goBack();
    else if (s.reload) await page.reload();
    else if (s.updateNotice) await showUpdatedNotice(page, origin);
    else if (s.partRecovery) await partRecovery({ page, origin, collectPageErrors, errors });
    else if (s.fill) await page.locator(s.fill).locator('visible=true').first().fill(s.folder ? proj : s.text ?? '');
    else throw new Error(`unknown step ${JSON.stringify(s)}`);
    // Wait for two animation frames and any finite animations, with a 150 ms fallback timer.
    // This does not signal that async work has finished. Those steps wait for their own results.
    await page.evaluate(() => new Promise(resolve => {
      let frames = 0, frame;
      const done = () => { cancelAnimationFrame(frame); clearTimeout(timer); resolve(); };
      const tick = () => {
        if (++frames >= 2 && !document.getAnimations().some(a =>
          a.playState === 'running' && a.effect?.getComputedTiming().endTime < Infinity)) done();
        else frame = requestAnimationFrame(tick);
      };
      const timer = setTimeout(done, 150);
      frame = requestAnimationFrame(tick);
    }));
  };
  const closeOverlays = async () => {
    for (let i = 0; i < 3 && (await page.locator('[role="dialog"], [role="menu"]').count()); i++) await page.keyboard.press('Escape');
    // A closed agent sheet takes its history entry off a moment later (AgentSheet.tsx goes Back after it unmounts). An address the next
    // row sets before that Back lands is undone by it, and the window ends on the page under the sheet (t-12180): wait until the window
    // no longer stands on a sheet's entry.
    await page.waitForFunction(() => !(history.state ?? {}).agoraSheet, null, { timeout: 6000 });
  };

  // The fake agent's "ask" outlives a route change. Escape only defers it. Return to
  // the agent that asked, deny its fixture request and wait for the turn to finish.
  const denyRequest = async (hash) => {
    const id = decodeURIComponent(hash).split('/').pop();
    if (!/^agent-[0-9]+$/.test(id)) throw new Error('missing fixture agent');
    // The touch context is signed in but cannot answer. Use the original trusted test
    // browser for this decision, just as for opening the device removal question.
    const owner = await desktop.newPage();
    try {
      owner.setDefaultTimeout(8000);
      collectPageErrors(owner, errors);
      await owner.goto(`${origin}/${hash}`);
      const card = owner.locator('[data-pinned-request]');
      await card.waitFor();
      if (await owner.locator('.attention-card').isVisible()) await owner.keyboard.press('Escape');
      await pressAnswer(card.getByRole('button', { name: 'Deny', exact: true }));
      await card.waitFor({ state: 'hidden' });
    } finally { await owner.close(); }
    // The node can still be blocked when the card goes away.
    const end = Date.now() + 8000;
    do {
      const row = run(['agent', 'list']).split('\n').find(line => line.startsWith(id + '\t'));
      const [, , state, running] = row?.split('\t') ?? [];
      if (running === 'running' && (state === 'idle' || state === 'done')) return;
      await page.waitForTimeout(100);
    } while (Date.now() < end);
    throw new Error(id + ' did not finish the request');
  };

  const walk = async (entries, label, pageErrors = errors) => {
    for (const e of entries) {
      if (only && e !== projectLookup && !e.id.startsWith(only)) continue;
      const before = pageErrors.length;
      let ok = true;
      let why = '';
      let request;
      const beforeSize = page.viewportSize();
      try {
        await closeOverlays();
        // A phone on its side: `true` is 844 × 390, or a size of the row's own.
        if (e.landscape) {
          const [width, height] = e.landscape === true ? [844, 390] : e.landscape;
          await page.setViewportSize({ width, height });
        }
        if (e.steps.some(s => s.copied !== undefined)) await page.evaluate(() => { window.__reachableCopy = undefined; });
        for (const s of e.steps) {
          await step(s);
          if (s.click === 'form [data-send]') {
            // Before the approval arrives Home can link to the agent instead of the request.
            if (e.id === 'home.overview-needs-link-opens') {
              await page.locator('[data-pinned-request]').getByRole('button', { name: 'Deny', exact: true }).waitFor();
            }
            // The next draft belongs to the running turn, after Send has cleared the previous text.
            if (e.id === 'agent.chat-stop-while-typing') {
              await page.locator('form:has([data-stop-turn]):not(:has([data-send])) textarea').waitFor();
            }
          }
          if (s.fill && s.text === 'ask') request = new URL(page.url()).hash;
        }
        if (e.expect) {
          ok = await page.locator(e.expect).first().waitFor({ state: 'visible', timeout: e.wait ?? 6000 }).then(() => true, () => false);
          if (!ok) why = `"${e.expect}" is not shown`;
        }
        if (ok && e.minHeight) {
          const height = await page.locator(e.expect).first().evaluate(el => el.getBoundingClientRect().height);
          ok = height >= e.minHeight;
          if (!ok) why = `"${e.expect}" is ${height}px high, expected at least ${e.minHeight}px`;
        }
        if (ok && e.menuHas) {
          const [button, names] = e.menuHas;
          await page.locator(button).locator('visible=true').first().click();
          const menu = page.locator('[role="menu"]').last();
          await menu.waitFor({ state: 'visible', timeout: 4000 });
          const offered = (await menu.locator('[role="menuitem"], [role="menuitemcheckbox"], [role="menuitemradio"]').allInnerTexts()).map((x) => x.trim());
          const missing = names.filter((n) => !offered.some((o) => o.toLowerCase().includes(n.toLowerCase())));
          ok = missing.length === 0;
          if (!ok) why = `the menu lacks ${missing.join(', ')} (it offers ${offered.join(' | ')})`;
          await page.keyboard.press('Escape');
        }
      } catch (err) {
        ok = false;
        why = String(err?.message ?? err).split('\n')[0];
      }
      // Even if an expectation failed, do not leave the next row a pending decision.
      if (request) {
        try { await denyRequest(request); }
        catch (err) {
          ok = false;
          why += (why ? '; ' : '') + 'request left open at ' + request + ': ' + String(err.message).split('\n')[0];
        }
      }
      if (e.landscape) await page.setViewportSize(beforeSize);
      const newErrors = pageErrors.slice(before);
      if (ok && newErrors.length) { ok = false; why = `page error: ${newErrors.join(' | ')}`; }
      // What the window shows instead, so a failure says where it ended.
      if (!ok) why += ` (at ${await page.evaluate(() => `${location.hash}, ${[...document.body.querySelectorAll('body > div > *, main')].slice(0, 6).map((el) => `${el.tagName.toLowerCase()}.${[...el.classList].slice(0, 2).join('.')}`).join(' ')}`).catch(() => '?')})`;
      check(ok, `${label} ${e.id}${why ? `: ${why}` : ''}`);
      // And what did not come to it, each line once: the first red row of a page names it.
      if (!ok) for (const line of takeTroubles(page)) console.log(`     ${line}`);
    }
  };

  // The empty Agents page offers Start only before this machine has any agents.
  await walk(list.empty, 'empty');
  await closeOverlays();

  // Something in every list: an agent in a project (a board, a change, a workspace) and a plain shell.
  run(['agent', 'start', 'fake-adapter', '--cwd', proj]);
  const shellId = run(['agent', 'start', 'shell', '--cwd', proj]).match(/agent-\d+/)?.[0];
  // One open task on the project's board, so what only shows with a task to give (an agent card's Give a task) can be reached.
  if (shellId) {
    const client = await meshRelay(stack.bin, stack.home, shellId, 'reachable-seed');
    const made = await client.tool('task_create', { title: 'Write the release notes' });
    if (made.error || made.rpcError) throw new Error('seed task: ' + JSON.stringify(made));
    client.close();
    // One long job of the shell agent's. A connection's tools are fixed when it starts, and the node turns jobs on once its check
    // answers, so a connection is made again until it lists job_submit.
    let submitted;
    const attempts = 40;
    let listed = 0;
    for (let i = 0; i < attempts && !submitted; i++) {
      const jobs = await meshRelay(stack.bin, stack.home, shellId, 'reachable-job');
      try {
        const tools = (await jobs.call('tools/list', {})).result?.tools;
        if (Array.isArray(tools)) listed++;
        if (Array.isArray(tools) && tools.some(t => t.name === 'job_submit')) {
          // One that has ended first (a job's Output is offered once it ended), then one that keeps running.
          const quick = await jobs.tool('job_submit', { argv: [process.execPath, '-e', 'console.log("done")'], class: 'bench', note: 'reachable seed, ended', timeout_s: 60 });
          if (quick.error || quick.rpcError || !quick.job_id) throw new Error('seed job: ' + JSON.stringify(quick));
          const endedJob = await jobs.tool('job_wait', { job_id: quick.job_id, timeout_s: 30 });
          if (endedJob?.job_id !== quick.job_id || endedJob.state !== 'done') throw new Error('seed job_wait: ' + JSON.stringify(endedJob));
          // A benchmark: it takes no memory cap, which a machine whose job scopes cannot hold one would end a test job for at once.
          submitted = await jobs.tool('job_submit', { argv: [process.execPath, '-e', 'console.log("started"); setTimeout(() => {}, 600000)'], class: 'bench', note: 'cekirdek_olcumu_'.repeat(8), timeout_s: 900 });
          if (submitted.error || submitted.rpcError) throw new Error('seed job: ' + JSON.stringify(submitted));
        }
      } finally { jobs.close(); }
      if (!submitted) await new Promise((r) => setTimeout(r, 500));
    }
    if (!submitted) throw new Error(`seed job: job_submit missing, ${listed} of ${attempts} tools/list calls returned a list`);
  }
  run(['agent', 'start', 'pasting-agent', '--cwd', proj]);
  // Keep the agents above in order (agent-1, agent-3).
  run(['agent', 'start', 'imaging-agent', '--setting', 'effort=high', '--cwd', proj]);

  // t-12780: the fake agent reports a session mode that skips asking, with no such launch option.
  run(['agent', 'start', 'session-agent', '--cwd', proj]);
  // ADR-0100 C. This script ends on Done. Open it after exit, from two fresh views.
  ended = run(['agent', 'start', 'last-output', '--cwd', proj]).match(/agent-\d+/)?.[0];

  await page.goto(`${origin}/#/`);
  await page.locator('nav.shell-bar').waitFor({ timeout: 30000 });
  await walk(list.desktop, 'desktop');
  if (needsProject && !projectId) throw new Error(`REACH_ONLY=${only} needs project.address.overview to read the scratch project id`);
  // A desktop row may end on a standalone page whose phone frame is not the window's .phone. The preview walk needs the main
  // window on this same trusted device; put it in a known place before changing its size (and before copying its storage below).
  await page.goto(`${origin}/#/agents`);
  await page.locator('main[data-place=agents]').waitFor({ timeout: 30000 });
  // Opening a preview needs the original trusted test device. The separate touch context below has only its sign-in.
  if (stack.hubPid && list.preview.some(row => !only || row.id.startsWith(only))) {
    await page.setViewportSize({ width: 390, height: 844 });
    await page.locator('.phone').first().waitFor();
    await walk(list.preview, 'phone');
  }

  // The phone: its own frame at a phone's size with a touch screen, in a window of its own that keeps this one's sign-in and storage.
  // Playwright's context options (`hasTouch`) instead of a CDP call, so the whole list runs under WebKit (E2E_ENGINE=webkit, the desktop
  // app's engine on macOS) as under Chromium. Both engines then match `(pointer: coarse)` and `(hover: none)` and give touch events, which
  // is what the app reads (not maxTouchPoints). The desktop window is closed first, so one window is open at a time, as before.
  const phone = await desktop.browser().newContext({ ignoreHTTPSErrors: true, viewport: { width: 390, height: 844 }, hasTouch: true,
    storageState: await desktop.storageState() });
  await page.close();
  page = await phone.newPage();
  page.setDefaultTimeout(8000);
  collectPageErrors(page, errors);
  await page.goto(`${origin}/#/`);
  await page.locator('.phone').first().waitFor({ timeout: 30000 });
  // A message agent-3 has not read, for its count on the phone. Sent here, so the wide walks above keep the panes they had. It comes
  // while the phone shows that agent's terminal, whose size it must not change (t-14604).
  if (shellId) {
    const size = () => page.locator('.xterm-screen').first().evaluate((e) => `${e.clientWidth}x${e.clientHeight}`);
    await page.goto(`${origin}/#/agent/laptop%2Fagent-3`);
    await page.locator('.xterm-screen').first().waitFor({ timeout: 30000 });
    await page.waitForTimeout(1500);
    // Its machine says once, two minutes after the agent's start, that no mail can reach it, and the phone gives that its own line. When
    // that falls between the two looks, the size changed for the line and not for the message: a second message is measured then.
    const noMail = () => page.locator('[data-phone-mail=none]').count();
    let before, after, line;
    for (let i = 1; i <= 2; i++) {
      line = await noMail();
      before = await size();
      const client = await meshRelay(stack.bin, stack.home, shellId, 'reachable-mail');
      const sent = await client.tool('send_message', { to: 'agent-3', body: 'The notes are ready.' });
      client.close();
      if (sent.error || sent.rpcError) throw new Error('seed message: ' + JSON.stringify(sent));
      await page.locator(`.phone__top button[aria-label*="${i}"][aria-label$="unread"]`).waitFor({ timeout: 15000 });
      await page.waitForTimeout(500);
      after = await size();
      if (await noMail() === line) break;
    }
    check(before === after, `phone: a message leaves the open terminal's size (${before}, then ${after})`);
    await page.goto(`${origin}/#/`);
  }
  await walk(list.phone, 'phone');

  // The phone has registered its own device on the same test sign-in. Only open
  // the question on the trusted computer. Never confirm it in this walk.
  if (stack.hubPid && list.deviceRemoval.some(row => !only || row.id.startsWith(only))) {
    const mobile = page;
    page = await desktop.newPage();
    collectPageErrors(page, errors);
    await page.goto(`${origin}/#/`);
    await page.locator('nav.shell-bar').waitFor({ timeout: 30000 });
    await walk(list.deviceRemoval, 'desktop');
    await page.close();
    page = mobile;
  }

  // t-14016: an agent its machine's restart interrupted, on the phone's Home with its Resume. Only an added node can be restarted here
  // (agent-313): it runs one fake chat agent, its restart leaves that agent "Stopped with its machine", and the node is stopped again
  // afterwards, so the tablet's walk below still finds the machines it did before.
  if ([...list.phoneRestart, ...list.phoneTrusted, ...list.desktopRestart, ...list.phoneReview].some(row => !only || row.id.startsWith(only))) {
    const peer = await stack.addNode({ id: 'restart-peer', project: proj, hostname: 'restart-peer' });
    try {
      await waitForPeer(stack.bin, peer, 'start');
      const lost = peer.run(['agent', 'start', 'fake-adapter', '--cwd', proj]).match(/agent-\d+/)?.[0];
      if (!lost) throw new Error('t-14016: the restart peer started no agent');
      await new Promise(resolve => setTimeout(resolve, 2000));
      await peer.restart();
      await waitForPeer(stack.bin, peer, 'restart');
      // A task an agent holds, so the phone's Show has an agent to filter by; and one the chat agent holds, whose card has its recorded
      // Conversation, Files and History in its menu, and Answer while the agent asks (t-16326).
      for (const [agent, title] of [[shellId, 'Sort the labels'], ['agent-1', 'Check the labels']]) {
        const holder = await meshRelay(stack.bin, stack.home, agent, 'reachable-claim');
        const taken = await holder.tool('task_create', { title });
        // Just after a node's restart the board can say it is not ready yet (`board.unavailable`); a person would press again too.
        let claimed;
        for (const until = Date.now() + 20_000; ;) {
          claimed = await holder.tool('task_claim', { task_id: taken.task_id });
          if (!JSON.stringify(claimed).includes('board.unavailable') || Date.now() > until) break;
          await new Promise(resolve => setTimeout(resolve, 500));
        }
        holder.close();
        if (claimed.error || claimed.rpcError) throw new Error('claimed task: ' + JSON.stringify([taken, claimed]));
      }
      await walk(list.phoneRestart, 'phone');
      // The touch window has the sign-in and no trusted device, so a machine refuses its answers. What a trusted phone has is walked in the
      // trusted browser at a phone's size (t-19125).
      if (list.phoneTrusted.some(row => !only || row.id.startsWith(only))) {
        const touch = page;
        page = await desktop.newPage();
        try {
          page.setDefaultTimeout(8000);
          collectPageErrors(page, errors);
          await page.setViewportSize({ width: 390, height: 844 });
          await page.goto(`${origin}/#/`);
          await page.locator('.phone').first().waitFor({ timeout: 30000 });
          await walk(list.phoneTrusted, 'phone');
        } finally { await page.close(); page = touch; }
      }
      // t-14151: the same agent's full page in a wide window.
      await page.setViewportSize({ width: 1280, height: 800 });
      await walk(list.desktopRestart, 'desktop');
      // t-19180: a report that waits for the person. Review is turned on last: no row above expects it.
      if (list.phoneReview.some(row => !only || row.id.startsWith(only))) {
        await goPlace(page, 'Projects');
        await openProjectTab(page, 'settings');
        await page.locator('[data-board-review-switch]').click();
        await page.locator('[data-review-confirm="on"] [data-review-confirm-go]').click();
        await page.locator('[data-board-review="on"]').waitFor();
        const holder = await meshRelay(stack.bin, stack.home, shellId, 'reachable-review');
        const held = (await holder.tool('task_list', { status: 'claimed' })).find(task => task.title === 'Sort the labels');
        const told = await holder.tool('task_complete', { task_id: held.task_id, summary: 'Sorted.' });
        holder.close();
        if (told.error || told.rpcError) throw new Error('reported task: ' + JSON.stringify(told));
      }
      await page.setViewportSize({ width: 390, height: 844 });
      await walk(list.phoneReview, 'phone');
    } finally {
      peer.stop();
    }
  }

  // The mailbox sample has a thread, an attachment and reported plan windows. No sign-in or delivery.
  if ([...list.demoMailbox, ...list.machineDemo].some(row => !only || row.id.startsWith(only))) {
    const mobile = page;
    const guest = await desktop.browser().newContext({ ignoreHTTPSErrors: true, viewport: { width: 1440, height: 900 } });
    try {
      page = await guest.newPage();
      page.setDefaultTimeout(8000);
      collectPageErrors(page, errors);
      let connected = false;
      page.on('websocket', () => { connected = true; });
      // Make Copy text offer the message for manual copying. Never write the host clipboard.
      await page.addInitScript(() => {
        if (new URL(location.href).searchParams.has('demo-machines')) localStorage.setItem('agora.attention.mode', 'off');
        Object.defineProperty(navigator, 'clipboard', { configurable: true, value: new URL(location.href).searchParams.has('demo-machines') ? {
          writeText: async text => { window.__reachableCopy = text; },
        } : undefined });
        document.execCommand = () => false;
      });
      // The named demo exports stay local to this signed-out context. A channel and two matching
      // readings exercise the real folder and account controls without changing the product samples.
      await page.route('**/assets/fixtures-*.js', route => {
        const original = JSON.stringify(route.request().url() + '?original');
        return route.fulfill({ contentType: 'text/javascript', body: `
          export * from ${original};
          import { demoAgents, demoMessages, demoQuota, demoMachines, demoApprovals, demoRestartCapabilities, galleryMachines, galleryPairing } from ${original};
          // Same-project, cross-project and cross-state helpers only in this isolated acceptance window.
          const starter = demoAgents.find(a => a.id === 'a1'), helper = demoAgents.find(a => a.id === 'a4'), sameProjectHelper = demoAgents.find(a => a.id === 'a9'), workingHelper = demoAgents.find(a => a.id === 'a2');
          if (starter && helper) { helper.parentId = starter.id; helper.parentName = starter.name; }
          if (starter && sameProjectHelper) { sameProjectHelper.parentId = starter.id; sameProjectHelper.parentName = starter.name; }
          if (helper && workingHelper) { workingHelper.parentId = helper.id; workingHelper.parentName = helper.name; }
          if (new URL(location.href).searchParams.has('demo-machines')) {
          if (location.hash !== '#/gallery') demoApprovals.splice(0);
          for (const machine of demoMachines) {
            if (machine.online) machine.capabilities = [...new Set([...(machine.capabilities ?? []), ...demoRestartCapabilities()])];
          }
          if (!demoMachines.some(m => m.id === 'reachable-missing')) demoMachines.push({
            id: 'reachable-missing', name: 'No readings fixture', os: 'linux', online: true, agentsRunning: 0, lastSeenMs: Date.now(),
          });
          // Samples in this signed-out context have no node or hub behind their callbacks.
          galleryMachines[0].capabilities.push('agent.start_grant.v1');
          const pairing = galleryPairing;
          pairing.canTrust = true;
          pairing.cards[0].device = { deviceId: 'reachable-sample', name: 'Sample device', publicKey: new Uint8Array(65).fill(4) };
          pairing.onOpen = async () => { pairing.window = { open: true, closesAtMs: Date.now() + 600000, pending: 1 }; return true; };
          pairing.onClose = async () => { pairing.window = { open: false, closesAtMs: 0, pending: 1 }; return true; };
          }
          demoMessages.push({ from: 'claude · amber', fromId: 'a1', to: '#review',
            body: '[#review] Check the draft', atMs: Date.now() - 1800000, crossMachine: false });
          for (const machineId of ['laptop', 'build']) demoQuota.push({
            machineId, tool: 'claude', window: 'five_hour', usedPercent: 43,
            resetsAtMs: Date.now() + 3600000, observedAtMs: Date.now() - 60000,
          });
        ` });
      });
      await page.goto(`${origin}/?demo-mailbox#/demo`);
      await page.locator('nav.shell-bar').waitFor();
      await walk(list.demoMailbox, 'sample');
      await walk(list.machineDemo, 'sample machines');
      check(!connected, 'sample mailbox and machines never open a hub connection');
    } finally {
      await guest.close();
      page = mobile;
    }
  }

  // The demo and the sign-in boundary need a phone that never signed in, without the desktop's storage.
  if (list.demoPhone.some(row => !only || row.id.startsWith(only))) {
    const mobile = page;
    const guest = await desktop.browser().newContext({ ignoreHTTPSErrors: true, viewport: { width: 390, height: 844 }, hasTouch: true });
    page = await guest.newPage();
    page.setDefaultTimeout(15000);
    collectPageErrors(page, errors);
    let connected = false;
    page.on('websocket', () => { connected = true; });
    await page.goto(`${origin}/#/demo`);
    await walk(list.demoPhone, 'signed-out phone');
    check(!connected, 'signed-out demo never opens a hub connection');
    await guest.close();
    page = mobile;
  }

  // A paused run from the demo, independent of the connected machine and the other phone walks.
  if (list.pausedFlow.some(row => !only || row.id.startsWith(only))) {
    const mobile = page;
    page = await phone.newPage();
    collectPageErrors(page, errors);
    await page.goto(`${origin}/?demo-flow=paused#/gallery`);
    await walk(list.pausedFlow, 'phone');
    await page.close();
    page = mobile;
  }

  // Keep the touch context. A narrow sidebar on a tablet uses the desktop shell.
  if (list.tablet.some(row => !only || row.id.startsWith(only))) {
    await page.setViewportSize({ width: 768, height: 1024 });
    await page.goto(`${origin}/#/agents`);
    await page.locator('nav.shell-bar').waitFor({ timeout: 30000 });
    // Update all agents appears only with two eligible machines. Keep the earlier single-machine walks unchanged.
    tabletPeer = await stack.addNode({ id: 'tablet-peer', project: proj, hostname: 'tablet-peer' });
    // Give the same project an agent on both machines for the shared board's To do column.
    await waitForPeer(stack.bin, tabletPeer, 'start');
    tabletPeer.run(['agent', 'start', 'fake-adapter', '--cwd', proj]);
    await walk(list.tablet, 'tablet');
  }
  // The last connected walk is over. Only the local disposable hub may be stopped.
  if (stack.hubPid && list.phoneDisconnected.some(row => !only || row.id.startsWith(only))) {
    await closeOverlays();
    await page.setViewportSize({ width: 390, height: 844 });
    await page.goto(`${origin}/#/machines`);
    await page.locator('.hub-strip__stats').waitFor();
    await page.locator('.machine-card').first().waitFor();
    await stack.stopHub();
    await walk(list.phoneDisconnected, 'phone');
  }
  // The trusted device above cannot see the first-use link. Open an independent window
  // with no device trusted on its machine. Stop at Settings without granting anything.
  if (list.untrusted.some(row => !only || row.id.startsWith(only))) {
    await stack.close();
    stack = undefined;
    stack = await startStack({ fresh: true });
    page = stack.page;
    page.setDefaultTimeout(8000);
    await walk(list.untrusted, 'untrusted', stack.errors);
  }
  } // unchanged normal reachable walk
} catch (err) {
  console.log(`FAIL the run stopped: ${err?.stack ?? err}`);
  failed++;
} finally {
  await stack?.close();
}
console.log(`${failed ? 'FAIL' : 'ok  '} reachable: ${passed} reached, ${failed} not`);
process.exit(failed ? 1 : 0);
