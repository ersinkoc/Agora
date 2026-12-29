import { goPlace } from './e2e-frame.mjs';

// Real compiled window, existing signed-out demo data only. No machine is asked to update or restart.
// Each check has its own contexts, so the caller's disclosure, language and live connection stay untouched.
export async function machineAllState({ page: caller, origin, collectPageErrors, errors, mode, onView }) {
  if (!['update', 'disclosure', 'agents'].includes(mode)) throw Error('Unknown All state check');
  const browser = caller.context().browser(), cases = [];
  for (const width of mode === 'update' ? [1440, 390] : mode === 'agents' ? [390] : [1440]) for (const theme of ['dark', 'light']) for (const language of ['en', 'tr']) {
    const height = width === 390 ? 844 : 1080;
    const context = await browser.newContext({ ignoreHTTPSErrors: true, viewport: { width, height }, hasTouch: width === 390, isMobile: width === 390, colorScheme: theme });
    let page, phase = 'open All';
    try {
      await context.addInitScript(({ theme, language }) => {
        localStorage.setItem('ui.language', language); localStorage.setItem('agora.theme', theme);
      }, { theme, language });
      page = await context.newPage(); collectPageErrors(page, errors);
      await page.goto(`${origin}/?demo-machines&demo-update&demo-lan#/demo`);
      await page.waitForFunction(({ theme, language }) => document.documentElement.lang === language && document.documentElement.dataset.theme === theme, { theme, language });
      const place = language === 'tr' ? 'Makineler' : 'Machines';
      const all = language === 'tr' ? 'Tüm makineler' : 'All machines';
      if (width === 390) await page.locator('.phone__bottom').getByRole('link', { name: place, exact: true }).tap();
      else await goPlace(page, place);
      const unfoldOffline = async () => {
        const closed = page.locator('[data-health-group=offline] .ide-group__head button[aria-expanded=false]');
        if (await closed.count()) await closed.click();
      };
      if (width !== 390) { await page.locator('[data-machine-list]').waitFor(); await unfoldOffline(); }
      const returnAll = async () => {
        await goPlace(page, place);
        await page.locator('.shell-list').getByRole('button', { name: new RegExp('^' + all) }).click();
        await page.locator('[data-machine-list]').waitFor();
      };
      await page.evaluate(() => document.fonts.ready);
      if (mode === 'agents') {
        phase = 'open phone agent group';
        const first = page.locator('article.machine-card').filter({ has: page.locator('details > summary') }).first();
        await first.waitFor();
        const id = await first.getAttribute('id');
        if (!id) throw Error('Machine card has no identity');
        const card = page.locator('article.machine-card[id=' + JSON.stringify(id) + ']');
        const group = card.locator('details').first();
        const openIs = async open => page.waitForFunction(({ id, open }) =>
          document.getElementById(id)?.querySelector('details')?.open === open, { id, open });
        const tabsVisit = async () => {
          await page.locator('[data-machine-fleet-tab=plans]').tap();
          await page.locator('[data-machine-fleet-tab=health]').tap();
        };
        await group.locator('summary').tap(); await openIs(true);
        phase = 'return from Plans';
        await tabsVisit(); await openIs(true);
        phase = 'return from machine';
        await card.getByRole('link', { name: new RegExp('^' + (language === 'tr' ? '.* makinesini yönet$' : 'Manage ')) }).tap();
        await page.locator('[data-part=overview]').waitFor();
        await page.locator('[data-phone-tab=machines]').tap(); await openIs(true);
        phase = 'phone and desktop width';
        await page.setViewportSize({ width: 1440, height: 1080 });
        await page.locator('[data-machine-list]').waitFor();
        await page.setViewportSize({ width: 390, height: 844 }); await openIs(true);
        await onView?.({ page, mode, width, theme, language, machine: id, returnedOpen: true });
        phase = 'explicit close';
        await group.locator('summary').tap(); await openIs(false);
        await tabsVisit(); await openIs(false);
        phase = 'new window visit';
        await group.locator('summary').tap(); await openIs(true);
        await page.reload(); await openIs(false);
        cases.push({ mode, width, theme, language, machine: id, returnedOpen: true, explicitClose: true, widthSwitch: true, reloadClosed: true });
      } else if (mode === 'update') {
        phase = 'read held update';
        const row = page.locator(width === 390 ? '#machine-studio.machine-card' : '[data-machine-health-row=studio]');
        const line = row.locator('[data-machine-update=working]');
        await line.waitFor(); await line.scrollIntoViewIfNeeded();
        const text = await line.locator('[data-machine-update-words]').innerText();
        if (!text.includes('0.3.50') || !text.startsWith(language === 'tr' ? 'Son bildirim:' : 'Last report:')) throw Error('Offline update lost its release or held-data wording: ' + text);
        const bounds = await line.evaluate(el => { const r = el.getBoundingClientRect(); return { left: r.left, right: r.right, width: innerWidth, scroll: el.scrollWidth, client: el.clientWidth }; });
        if (bounds.left < -1 || bounds.right > bounds.width + 1 || bounds.scroll > bounds.client + 1) throw Error('Update words overflow: ' + JSON.stringify(bounds));
        cases.push({ mode, width, theme, language, text, bounds });
        await onView?.({ page, mode, width, theme, language });
      } else {
        for (const id of ['laptop', 'studio']) {
          phase = 'open row ' + id;
          await unfoldOffline();
          const row = page.locator(`[data-machine-health-row=${id}]`), toggle = row.locator('.machine-list__toggle');
          await toggle.click();
          await row.locator('[data-machine-inline]').waitFor();
          await row.locator('[data-machine-page]').click();
          await page.locator(`#machine-${id}[data-part=overview]`).waitFor();
          phase = 'return from machine ' + id; await returnAll();
          await page.locator(`[data-machine-health-row=${id}][data-expanded] [data-machine-inline]`).waitFor();
          phase = 'fleet tab visit ' + id;
          await page.locator('[data-machine-fleet-tab=jobs]').click(); await page.locator('[data-fleet-jobs]').waitFor();
          await page.locator('[data-machine-fleet-tab=health]').click();
          await page.locator(`[data-machine-health-row=${id}][data-expanded] [data-machine-inline]`).waitFor();
          phase = 'phone and desktop width ' + id;
          await page.setViewportSize({ width: 390, height: 844 });
          await page.locator('.page-frame--phone, .phone').first().waitFor();
          await page.setViewportSize({ width: 1440, height: 1080 });
          await page.locator(`[data-machine-health-row=${id}][data-expanded] [data-machine-inline]`).waitFor();
          await onView?.({ page, mode, width, theme, language, machine: id });
          phase = 'close row ' + id;
          await page.locator(`[data-machine-health-row=${id}] .machine-list__toggle`).click();
          await page.locator(`[data-machine-health-row=${id}] [data-machine-page]`).click();
          await page.locator(`#machine-${id}[data-part=overview]`).waitFor(); await returnAll();
          if (await page.locator(`[data-machine-health-row=${id}] [data-machine-inline]`).count()) throw Error('Explicitly closed row reopened');
          cases.push({ mode, width, theme, language, machine: id, returnedOpen: true, explicitClose: true, widthSwitch: true });
        }
      }
    } catch (error) {
      const state = page && !page.isClosed() ? await page.evaluate(() => ({ hash: location.hash, lang: document.documentElement.lang,
        rows: [...document.querySelectorAll('[data-machine-health-row]')].map(e => ({ id: e.getAttribute('data-machine-health-row'), expanded: e.hasAttribute('data-expanded') })),
        groups: [...document.querySelectorAll('[data-health-group]')].map(e => ({ id: e.getAttribute('data-health-group'), expanded: e.querySelector('button')?.getAttribute('aria-expanded') })) })).catch(() => undefined) : undefined;
      throw Error(`machineAllState ${mode} ${width}px ${theme} ${language} ${phase}: ${String(error).replace(/\s+/g, ' ')}; ${JSON.stringify(state)}`);
    } finally { await context.close(); }
  }
  return cases;
}
