import { withUpdatedResponse } from './update-notice-fixture.mjs';

// Test-only chronology: distinguish an intercepted press from a part which recovered before its Retry was pressed.
function traceRecovery() {
  const trace = window.__partRecoveryTrace = [], now = () => performance.now();
  for (const type of ['online', 'offline', 'pageshow', 'pagehide', 'beforeunload']) addEventListener(type, () => {
    if (trace.length < 100) trace.push({ t: now(), type });
  });
  let previous;
  const changed = () => {
    const state = { unavailable: document.querySelectorAll('[data-part-unavailable]').length,
      jobs: document.querySelectorAll('[data-fleet-jobs]').length, updated: document.querySelectorAll('[data-part-updated], [data-updated-notice]').length };
    const key = JSON.stringify(state);
    if (key !== previous && trace.length < 100) { previous = key; trace.push({ t: now(), type: 'dom', ...state }); }
  };
  new MutationObserver(changed).observe(document, { childList: true, subtree: true }); changed();
}

async function clickDetails(locator) {
  return locator.evaluateAll(elements => ({
    t: performance.now(), hash: location.hash, timeOrigin: performance.timeOrigin,
    unavailable: document.querySelectorAll('[data-part-unavailable]').length,
    jobs: document.querySelectorAll('[data-fleet-jobs]').length,
    updated: document.querySelectorAll('[data-part-updated], [data-updated-notice]').length,
    trace: window.__partRecoveryTrace ?? [],
    buttons: elements.map(element => {
      const rect = element.getBoundingClientRect(), x = rect.left + rect.width / 2, y = rect.top + rect.height / 2;
      const inside = x >= 0 && x < innerWidth && y >= 0 && y < innerHeight, hit = inside ? document.elementFromPoint(x, y) : null;
      return { text: element.textContent?.trim(), disabled: !!element.disabled, rect: rect.toJSON(), point: { x, y }, inside,
        receives: !!hit && (hit === element || element.contains(hit)), hit: hit?.outerHTML.slice(0, 400) };
    }),
  }));
}

async function press(locator, width, mode, name) {
  const before = await clickDetails(locator);
  console.log(`part-recovery press ${width} ${mode} ${name}: ${JSON.stringify(before)}`);
  try { await locator.click(); }
  catch (error) {
    const after = await clickDetails(locator).catch(failure => ({ snapshotFailure: String(failure) }));
    throw new Error(`part-recovery ${width} ${mode} ${name} click failed; before=${JSON.stringify(before)}; after=${JSON.stringify(after)}`, { cause: error });
  }
}

// First-use failures and recovery use the real built chunks, never a stand-in React view.
export async function partRecovery({ page, origin, collectPageErrors, errors }) {
  const browser = page.context().browser(), storageState = await page.context().storageState();
  const results = [];
  for (const width of [390, 1280]) for (const mode of ['online', 'manual']) {
    const context = await browser.newContext({ ignoreHTTPSErrors: true, viewport: { width, height: 844 },
      hasTouch: width === 390, isMobile: width === 390, storageState });
    try {
      await context.addInitScript(() => {
        localStorage.setItem('ui.language', 'en');
        // The draft's Add project footer belongs to project grouping; other reachable rows may leave the caller grouped by machine.
        localStorage.setItem('agora.fleet.group', 'project');
      });
      await context.addInitScript(traceRecovery);
      const probe = await context.newPage(); collectPageErrors(probe, errors);
      let blocked = true;
      if (mode === 'manual') await probe.route('**/*', route => {
        const request = route.request(), url = new URL(request.url());
        if (blocked && (/\/assets\/FleetJobs-[^/]+\.js$/.test(url.pathname)
          || (request.resourceType() === 'fetch' && url.origin === origin && url.pathname === '/'))) return route.abort('failed');
        return route.continue();
      });
      await probe.goto(`${origin}/${width === 1280 ? '#/agents' : '#/machines'}`);
      if (width === 1280) {
        await press(probe.locator('[data-project-add-open=foot]'), width, mode, 'open draft before recovery');
        await probe.locator('[data-project-add] input[aria-label="Working folder"]').fill('/offline-unsent-project');
        await probe.keyboard.press('Escape');
        await probe.evaluate(() => { location.hash = '#/machines'; });
      }
      await probe.locator('[data-machine-fleet-tab=jobs]').waitFor();
      const timeOrigin = await probe.evaluate(() => performance.timeOrigin);
      if (mode === 'online') await context.setOffline(true);
      await press(probe.locator('[data-machine-fleet-tab=jobs]'), width, mode, 'open Jobs');
      const unavailable = probe.locator('[data-part-unavailable]'); await unavailable.waitFor({ timeout: 15000 });
      // The part first says it could not load; the connection's own words follow once the window has asked the server.
      await unavailable.filter({ hasText: 'Cannot reach your Agora. Retrying…' }).waitFor({ timeout: 15000 })
        .catch(async () => { throw Error(`${width} ${mode}: wrong connection words: ${await unavailable.innerText().catch(() => 'the part is gone')}`); });
      if (await probe.locator('[data-part-updated], [data-updated-notice]').count()) throw Error(`${width} ${mode}: network failure claimed an update`);
      if (mode === 'online') await context.setOffline(false);
      else { blocked = false; await press(unavailable.getByRole('button', { name: 'Retry now', exact: true }), width, mode, 'Retry now'); }
      await probe.locator('[data-fleet-jobs]').waitFor({ timeout: 15000 });
      if (await probe.locator('[data-part-unavailable], [data-part-updated], [data-updated-notice]').count()) throw Error(`${width} ${mode}: recovery did not replace only the failed part`);
      if (await probe.evaluate(() => performance.timeOrigin) !== timeOrigin) throw Error('Recovery reloaded the document');
      if (width === 1280) {
        await probe.evaluate(() => { location.hash = '#/agents'; });
        await press(probe.locator('[data-project-add-open=foot]'), width, mode, 'reopen draft after recovery');
        if (await probe.locator('[data-project-add] input[aria-label="Working folder"]').inputValue() !== '/offline-unsent-project') throw Error('Part recovery lost the unsent project');
      }
      results.push({ width, mode, recovered: true, sameDocument: true, draftRetained: width === 1280 });
    } finally { await context.close(); }
  }
  // A genuinely changed build keeps Reload and the existing unsent-project guard.
  const context = await browser.newContext({ ignoreHTTPSErrors: true, viewport: { width: 1280, height: 900 }, storageState });
  try {
    await context.addInitScript(() => {
      localStorage.setItem('ui.language', 'en');
      localStorage.setItem('agora.fleet.group', 'project');
    });
    await context.addInitScript(traceRecovery);
    const probe = await context.newPage(); collectPageErrors(probe, errors);
    await probe.goto(`${origin}/#/agents`);
    await press(probe.locator('[data-project-add-open=foot]'), 1280, 'changed-build', 'open draft before update');
    await probe.locator('[data-project-add] input[aria-label="Working folder"]').fill('/unfinished-part-recovery');
    await probe.keyboard.press('Escape');
    await probe.route(/\/assets\/FleetJobs-[^/]+\.js$/, route => route.abort('failed'));
    await withUpdatedResponse(probe, origin, async () => {
      await probe.evaluate(() => { location.hash = '#/machines?view=jobs'; });
      await probe.locator('[data-part-updated]').waitFor({ timeout: 15000 });
      await press(probe.locator('[data-updated-reload]').first(), 1280, 'changed-build', 'Reload');
      await probe.getByRole('button', { name: 'Keep editing', exact: true }).waitFor();
      await probe.keyboard.press('Escape');
      if (await probe.locator('[data-danger]').count()) throw Error('Reload guard did not keep editing');
    });
    await probe.evaluate(() => { location.hash = '#/agents'; });
    await press(probe.locator('[data-project-add-open=foot]'), 1280, 'changed-build', 'reopen draft after update');
    if (await probe.locator('[data-project-add] input[aria-label="Working folder"]').inputValue() !== '/unfinished-part-recovery') throw Error('The update flow lost the unsent draft');
    results.push({ width: 1280, mode: 'changed-build', draftRetained: true, manualReloadGuard: true });
  } finally { await context.close(); }
  return results;
}
