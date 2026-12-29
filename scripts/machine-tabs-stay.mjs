// Exercise the real phone routes in isolated signed-in contexts. Keep the caller's window unchanged.
export async function machineTabsStay({ page, origin, collectPageErrors, errors, onView }) {
  const browser = page.context().browser(), storageState = await page.context().storageState();
  const views = [], tabs = ['health', 'plans', 'jobs', 'updates', 'map'];
  const addresses = ['#/machines', '#/machines/plans', '#/machines?view=jobs', '#/machines?view=updates', '#/machines/map'];
  for (const width of [320, 390]) for (const theme of ['dark', 'light']) {
    const context = await browser.newContext({ ignoreHTTPSErrors: true, viewport: { width, height: width === 320 ? 640 : 844 },
      hasTouch: true, isMobile: true, colorScheme: theme, storageState });
    try {
      await context.addInitScript(theme => {
        localStorage.setItem('ui.language', 'tr'); localStorage.setItem('agora.theme', theme); localStorage.setItem('agora.map.view', 'map');
      }, theme);
      let probe = await context.newPage(); collectPageErrors(probe, errors);
      const measure = async (tab, mode) => {
        const selected = probe.locator(`[data-machine-fleet-tab=${tab}][aria-current=page]`);
        await selected.waitFor({ timeout: 15000 });
        await probe.waitForFunction(theme => document.documentElement.lang === 'tr' && document.documentElement.dataset.theme === theme, theme);
        await probe.evaluate(() => document.fonts.ready);
        await probe.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
        const view = await selected.evaluate(el => {
          const r = el.getBoundingClientRect(), nav = el.closest('nav').getBoundingClientRect();
          return { top: nav.top, inner: innerWidth, scroll: document.documentElement.scrollWidth, scale: visualViewport?.scale,
            visible: r.left >= nav.left - 1 && r.right <= nav.right + 1, count: document.querySelectorAll('[data-machine-fleet-tab]').length };
        });
        if (view.inner !== width || view.scroll > width || Math.abs(view.scale - 1) > .001 || !view.visible || view.count !== 5) throw Error(`${width} ${theme} ${tab}: ${JSON.stringify(view)}`);
        if (Math.abs(view.top - reference) > 1) {
          const layout = await selected.evaluate(element => {
            const header = document.querySelector('.page-frame__phonebar'), slot = element.closest('.phone-machine-tabs');
            return { scrollY, header: header?.getBoundingClientRect().toJSON(), slot: slot?.getBoundingClientRect().toJSON(),
              tap: getComputedStyle(document.documentElement).getPropertyValue('--tap'), coarse: matchMedia('(pointer:coarse)').matches };
          });
          throw Error(`${width} ${theme} ${tab} ${mode}: tabs moved from ${reference} to ${view.top}; ${JSON.stringify(layout)}`);
        }
        views.push({ width, theme, tab, mode, ...view });
        if (onView) await onView(probe, { width, theme, tab, mode, ...view });
      };
      await probe.goto(`${origin}/#/machines`);
      await probe.locator('[data-machine-fleet-tab=health][aria-current=page]').waitFor({ timeout: 15000 });
      await probe.waitForFunction(theme => document.documentElement.lang === 'tr' && document.documentElement.dataset.theme === theme, theme);
      await probe.evaluate(() => document.fonts.ready);
      await probe.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
      const reference = await probe.locator('[data-machine-fleet-tab=health]').evaluate(el => el.closest('nav').getBoundingClientRect().top);
      for (const tab of tabs) { await probe.locator(`[data-machine-fleet-tab=${tab}]`).tap(); await measure(tab, 'tap'); }
      // Map retains its existing Map / 3D / Plan selector and Back, in addition to the fleet strip.
      if (await probe.locator('.phone-office [data-office-views] button').count() !== 3) throw Error('Map lost a view choice');
      await probe.locator('.phone-office .fleet-map').waitFor({ timeout: 15000 });
      if (!await probe.locator('.page-frame__phonebar button').first().isVisible()) throw Error('Map lost Back');
      await probe.getByRole('button', { name: 'Geri', exact: true }).tap();
      await measure('updates', 'back');
      await probe.locator('[data-machine-fleet-tab=map]').tap();
      // Fill the real update slot with no dock or bottom bar: the map still owns the remaining scroll area.
      // The response contains an actual different bootstrap identity, so a failed load is not mistaken for update evidence.
      const currentHTML = await (await probe.request.get(`${origin}/`)).text();
      const changedHTML = currentHTML.replace(/(src="\/assets\/index-)[^"]+(\.js")/, '$1d53-changed$2');
      if (changedHTML === currentHTML) throw Error('Bootstrap identity was not found in the update fixture');
      const atRoot = url => url.origin === origin && url.pathname === '/' && !url.search;
      const changedResponse = route => route.request().resourceType() === 'fetch'
        ? route.fulfill({ status: 200, contentType: 'text/html', body: changedHTML }) : route.continue();
      await probe.route(atRoot, changedResponse);
      try {
        await probe.evaluate(() => window.dispatchEvent(Object.assign(new Event('vite:preloadError', { cancelable: true }), { payload: new Error('Unable to preload CSS for /assets/reachable-window.css') })));
        await probe.locator('[data-phone-update-slot] [data-updated-reload]').waitFor();
      } finally { await probe.unroute(atRoot, changedResponse); }
      await measure('map', 'notice');
      const main = await probe.locator('.phone__main').boundingBox();
      if (!main || main.height < 44 || main.y + main.height > (width === 320 ? 640 : 844) + 1) throw Error('Map lost its main area with a notice and no footer');
      for (let i = 0; i < tabs.length; i++) {
        await probe.evaluate(hash => { location.hash = hash; }, addresses[i]);
        await measure(tabs[i], 'address');
      }
      // A new document entered on Map has no previous route in its trail.
      await probe.close(); probe = await context.newPage(); collectPageErrors(probe, errors);
      await probe.goto(`${origin}/#/machines/map`);
      await probe.getByRole('button', { name: 'Geri', exact: true }).tap();
      await measure('health', 'direct-map-back');
    } finally { await context.close(); }
  }
  return views;
}
