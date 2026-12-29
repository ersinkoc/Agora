import { withUpdatedResponse } from './update-notice-fixture.mjs';

// First-use failures and recovery use the real built chunks, never a stand-in React view.
export async function partRecovery({ page, origin, collectPageErrors, errors }) {
  const browser = page.context().browser(), storageState = await page.context().storageState();
  const results = [];
  for (const width of [390, 1280]) for (const mode of ['online', 'manual']) {
    const context = await browser.newContext({ ignoreHTTPSErrors: true, viewport: { width, height: 844 },
      hasTouch: width === 390, isMobile: width === 390, storageState });
    try {
      await context.addInitScript(() => localStorage.setItem('ui.language', 'en'));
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
        await probe.locator('[data-project-add-open=foot]').click();
        await probe.locator('[data-project-add] input[aria-label="Working folder"]').fill('/offline-unsent-project');
        await probe.keyboard.press('Escape');
        await probe.evaluate(() => { location.hash = '#/machines'; });
      }
      await probe.locator('[data-machine-fleet-tab=jobs]').waitFor();
      const timeOrigin = await probe.evaluate(() => performance.timeOrigin);
      if (mode === 'online') await context.setOffline(true);
      await probe.locator('[data-machine-fleet-tab=jobs]').click();
      const unavailable = probe.locator('[data-part-unavailable]'); await unavailable.waitFor({ timeout: 15000 });
      if (!(await unavailable.innerText()).includes('Cannot reach your Agora. Retrying…')) throw Error(`${width} ${mode}: wrong connection words`);
      if (await probe.locator('[data-part-updated], [data-updated-notice]').count()) throw Error(`${width} ${mode}: network failure claimed an update`);
      if (mode === 'online') await context.setOffline(false);
      else { blocked = false; await unavailable.getByRole('button', { name: 'Retry now', exact: true }).click(); }
      await probe.locator('[data-fleet-jobs]').waitFor({ timeout: 15000 });
      if (await probe.locator('[data-part-unavailable], [data-part-updated], [data-updated-notice]').count()) throw Error(`${width} ${mode}: recovery did not replace only the failed part`);
      if (await probe.evaluate(() => performance.timeOrigin) !== timeOrigin) throw Error('Recovery reloaded the document');
      if (width === 1280) {
        await probe.evaluate(() => { location.hash = '#/agents'; });
        await probe.locator('[data-project-add-open=foot]').click();
        if (await probe.locator('[data-project-add] input[aria-label="Working folder"]').inputValue() !== '/offline-unsent-project') throw Error('Part recovery lost the unsent project');
      }
      results.push({ width, mode, recovered: true, sameDocument: true, draftRetained: width === 1280 });
    } finally { await context.close(); }
  }
  // A genuinely changed build keeps Reload and the existing unsent-project guard.
  const context = await browser.newContext({ ignoreHTTPSErrors: true, viewport: { width: 1280, height: 900 }, storageState });
  try {
    await context.addInitScript(() => localStorage.setItem('ui.language', 'en'));
    const probe = await context.newPage(); collectPageErrors(probe, errors);
    await probe.goto(`${origin}/#/agents`);
    await probe.locator('[data-project-add-open=foot]').click();
    await probe.locator('[data-project-add] input[aria-label="Working folder"]').fill('/unfinished-part-recovery');
    await probe.keyboard.press('Escape');
    await probe.route(/\/assets\/FleetJobs-[^/]+\.js$/, route => route.abort('failed'));
    await withUpdatedResponse(probe, origin, async () => {
      await probe.evaluate(() => { location.hash = '#/machines?view=jobs'; });
      await probe.locator('[data-part-updated]').waitFor({ timeout: 15000 });
      await probe.locator('[data-updated-reload]').first().click();
      await probe.getByRole('button', { name: 'Keep editing', exact: true }).waitFor();
      await probe.keyboard.press('Escape');
      if (await probe.locator('[data-danger]').count()) throw Error('Reload guard did not keep editing');
    });
    await probe.evaluate(() => { location.hash = '#/agents'; });
    await probe.locator('[data-project-add-open=foot]').click();
    if (await probe.locator('[data-project-add] input[aria-label="Working folder"]').inputValue() !== '/unfinished-part-recovery') throw Error('The update flow lost the unsent draft');
    results.push({ width: 1280, mode: 'changed-build', draftRetained: true, manualReloadGuard: true });
  } finally { await context.close(); }
  return results;
}
