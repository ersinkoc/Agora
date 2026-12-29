// A changed bootstrap response is positive update evidence; a bare preload event is not.
export async function withUpdatedResponse(page, origin, run) {
  const current = await (await page.request.get(`${origin}/`)).text();
  const changed = current.replace(/(src="\/assets\/index-)[^"]+(\.js")/, '$1reachable-changed$2');
  if (changed === current) throw Error('The update fixture could not find the bootstrap module');
  const atRoot = url => url.origin === origin && url.pathname === '/' && !url.search;
  const respond = route => route.request().resourceType() === 'fetch'
    ? route.fulfill({ status: 200, contentType: 'text/html', body: changed }) : route.continue();
  await page.route(atRoot, respond);
  try { return await run(); } finally { await page.unroute(atRoot, respond); }
}

export async function showUpdatedNotice(page, origin) {
  await withUpdatedResponse(page, origin, async () => {
    // Let background prefetches finish without making them user-visible failures.
    for (let attempt = 0; attempt < 30; attempt++) {
      await page.evaluate(() => window.dispatchEvent(Object.assign(new Event('vite:preloadError', { cancelable: true }), { payload: new Error('Unable to preload CSS for /assets/reachable-window.css') })));
      if (await page.locator('[data-updated-notice]').count()) return;
      await page.waitForTimeout(100);
    }
    throw Error('The confirmed replacement build was not announced');
  });
}
