// A Chromium-only environment override; the ordinary five-tab guard runs under both engines.
export async function machineTabsNotch({ page, origin, collectPageErrors, errors }) {
  const browser = page.context().browser();
  if (browser.browserType().name() !== 'chromium') {
    console.log('note: notch environment override requires Chromium; ordinary phone geometry still runs under this engine');
    return [];
  }
  const storageState = await page.context().storageState(), views = [];
  for (const width of [320, 390]) for (const height of [844, 390]) for (const top of [0, 47]) {
    const context = await browser.newContext({ ignoreHTTPSErrors: true, viewport: { width, height }, hasTouch: true, isMobile: true, storageState });
    try {
      await context.addInitScript(() => { localStorage.setItem('ui.language', 'tr'); localStorage.setItem('agora.map.view', 'map'); });
      const probe = await context.newPage(); collectPageErrors(probe, errors);
      const cdp = await context.newCDPSession(probe); await cdp.send('Emulation.setSafeAreaInsetsOverride', { insets: { top } });
      await probe.goto(`${origin}/#/machines`); let baseline;
      for (const tab of ['health', 'plans', 'jobs', 'updates', 'map']) {
        await probe.locator(`[data-machine-fleet-tab=${tab}]`).tap();
        const selected = probe.locator(`[data-machine-fleet-tab=${tab}][aria-current=page]`); await selected.waitFor();
        const view = await selected.evaluate(element => {
          const button = document.querySelector('.page-frame__phonebar button').getBoundingClientRect();
          return { tabs: element.closest('nav').getBoundingClientRect().top, button: button.top, hit: button.height, scroll: document.documentElement.scrollWidth };
        });
        baseline ??= view.tabs;
        if (view.button < top || view.hit < 44 || view.scroll > width || Math.abs(view.tabs - baseline) > 1 || Math.abs(view.tabs - (72 + top)) > 1) {
          throw Error(`notch ${width}x${height} safe${top} ${tab}: ${JSON.stringify(view)}`);
        }
        views.push({ width, height, top, tab, ...view });
      }
      await cdp.detach();
    } finally { await context.close(); }
  }
  return views;
}
