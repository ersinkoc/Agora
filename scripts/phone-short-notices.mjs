// The real window: all five Machines destinations remain reachable with a refused-copy notice.
// Contexts keep the caller's language, width, theme, clipboard and sign-in state unchanged.
export async function phoneShortNotices({ page: caller, origin, collectPageErrors, errors }) {
  const browser = caller.context().browser(), storageState = await caller.context().storageState();
  const routes = [['health', '#/machines'], ['plans', '#/machines/plans'], ['jobs', '#/machines?view=jobs'], ['updates', '#/machines?view=updates'], ['map', '#/machines/map']];
  const cases = [];
  for (const width of [320, 390]) for (const theme of ['dark', 'light']) {
    const height = width === 320 ? 640 : 844;
    const context = await browser.newContext({ ignoreHTTPSErrors: true, viewport: { width, height }, hasTouch: true, isMobile: true, colorScheme: theme, storageState });
    let probe, phase = 'open Machines';
    try {
      await context.addInitScript(theme => {
        localStorage.setItem('ui.language', 'tr'); localStorage.setItem('agora.theme', theme);
        Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText: async () => { throw new DOMException('refused', 'NotAllowedError'); } } });
        const command = document.execCommand?.bind(document);
        document.execCommand = (...args) => args[0] === 'copy' ? false : command?.(...args) ?? false;
      }, theme);
      const page = probe = await context.newPage(); collectPageErrors(page, errors);
      await page.goto(`${origin}/#/machines`);
      await page.waitForFunction(theme => document.documentElement.lang === 'tr' && document.documentElement.dataset.theme === theme, theme);
      const manage = page.locator('.machine-card__actions > a[href^="#/machines/"]').first();
      phase = 'find Manage';
      await manage.waitFor(); const address = await manage.getAttribute('href');
      phase = 'copy machine ID';
      await page.goto(`${origin}/${address}/settings`);
      await page.getByRole('button', { name: 'Makine kimliğini kopyala', exact: true }).tap();
      await page.locator('[data-copy-refused]').waitFor();
      const selected = await page.evaluate(() => {
        const code = document.querySelector('[data-copy-refused] code'); window.__n56CopyNode = code;
        return { text: code?.textContent, selected: document.getSelection()?.toString(), focused: document.activeElement === code };
      });
      if (!selected.focused || selected.text !== selected.selected) throw Error(`Copy text lost selection/focus: ${JSON.stringify(selected)}`);
      for (const [tab, address] of routes) {
        phase = `open fleet ${tab}`;
        if (tab === 'health') await page.evaluate(hash => { location.hash = hash; }, address);
        else await page.locator(`[data-machine-fleet-tab=${tab}]`).tap();
        await page.locator(`[data-machine-fleet-tab=${tab}][aria-current=page]`).waitFor(); await page.evaluate(() => document.fonts.ready);
        await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
        const measure = () => {
          const notice = document.querySelector('[data-copy-refused]'), rect = notice.getBoundingClientRect();
          const targets = [...document.querySelectorAll('button,a[href],input,textarea,select,summary,[role=tab]')].filter(el => !el.closest('.window-notices') && !el.disabled);
          const intersections = targets.flatMap(element => {
            const r = element.getBoundingClientRect();
            let visible = { left: Math.max(0, r.left), right: Math.min(innerWidth, r.right), top: Math.max(0, r.top), bottom: Math.min(innerHeight, r.bottom) };
            for (let parent = element.parentElement; parent; parent = parent.parentElement) {
              const style = getComputedStyle(parent), box = parent.getBoundingClientRect();
              if (/^(hidden|clip|auto|scroll)$/.test(style.overflowX)) { visible.left = Math.max(visible.left, box.left); visible.right = Math.min(visible.right, box.right); }
              if (/^(hidden|clip|auto|scroll)$/.test(style.overflowY)) { visible.top = Math.max(visible.top, box.top); visible.bottom = Math.min(visible.bottom, box.bottom); }
            }
            const left = Math.max(visible.left, rect.left), right = Math.min(visible.right, rect.right), top = Math.max(visible.top, rect.top), bottom = Math.min(visible.bottom, rect.bottom);
            if (right <= left || bottom <= top || !r.width || !r.height || getComputedStyle(element).visibility === 'hidden') return [];
            const x = (left + right) / 2, y = (top + bottom) / 2, hit = document.elementFromPoint(x, y), cx = r.left + r.width / 2, cy = r.top + r.height / 2;
            const center = cx >= visible.left && cx < visible.right && cy >= visible.top && cy < visible.bottom ? document.elementFromPoint(cx, cy) : null;
            return [{ tag: element.tagName, text: (element.getAttribute('aria-label') ?? element.textContent ?? '').trim().slice(0, 130),
              tab: element.getAttribute('data-machine-fleet-tab'), rect: r.toJSON(), visible, overlap: { left, right, top, bottom }, point: { x, y },
              hit: hit?.outerHTML.slice(0, 250), interceptedByNotice: !!hit?.closest('[data-copy-refused]'), centerInterceptedByNotice: !!center?.closest('[data-copy-refused]') }];
          });
          const main = document.querySelector('.page-frame main, .phone__main'), firstControl = main?.querySelector('button,a[href],input,textarea,select,summary');
          return { targetCount: targets.length, summaryCount: [...document.querySelectorAll('.machine-phone-summary > summary')].filter(el => {
              const r = el.getBoundingClientRect();
              return r.width > 0 && r.height > 0 && r.left < innerWidth && r.right > 0 && r.top < innerHeight && r.bottom > 0 && getComputedStyle(el).visibility !== 'hidden';
            }).length, main: main?.getBoundingClientRect().toJSON(), firstControl: firstControl?.getBoundingClientRect().toJSON(),
            bar: document.querySelector('.page-frame__phonenav')?.getBoundingClientRect().toJSON(),
            close: notice.querySelector('button')?.getBoundingClientRect().toJSON(),
            nav: document.querySelector('[data-machine-fleet-tab]')?.closest('nav')?.getBoundingClientRect().toJSON(),
            sameCopyNode: notice.querySelector('code') === window.__n56CopyNode, notice: rect.toJSON(), text: notice.textContent, intersections, blocked: intersections.filter(x => x.interceptedByNotice).length,
            blockedCenters: intersections.filter(x => x.centerInterceptedByNotice).length, inner: innerWidth, scroll: document.documentElement.scrollWidth, scale: visualViewport?.scale };
        };
        const measurement = await page.evaluate(measure);
        if (!measurement.targetCount || !measurement.main || !measurement.firstControl || (tab === 'health' && !measurement.summaryCount)
          || measurement.blocked || measurement.blockedCenters || !measurement.sameCopyNode
          || measurement.close.width < 44 || measurement.close.height < 44 || measurement.scroll > width
          || Math.abs(measurement.nav.y - 72) > 1 || (measurement.bar && measurement.notice.bottom > measurement.bar.top + 1))
          throw Error(`Native notice missed bounds: ${JSON.stringify({ width, theme, tab, measurement })}`);
        cases.push({ width, height, theme, tab, selected, ...measurement });
      }
      await page.locator('[data-copy-refused] button').tap();
      if (await page.locator('[data-copy-refused]').count()) throw Error('Notice Close did not work');
      // A long machine overview must scroll its body without squeezing its four section links to a one-pixel row.
      phase = 'open machine section row';
      await page.goto(`${origin}/${address}`);
      const machineTabs = page.locator('[data-machine-part=overview]').locator('..');
      await machineTabs.waitFor();
      if ((await machineTabs.boundingBox()).height < 44) throw Error(`Machine section row collapsed at ${width}px`);
      for (const part of ['updates', 'permissions', 'settings', 'overview']) {
        phase = `machine part ${part}`;
        await page.locator(`[data-machine-part=${part}]`).tap();
        await page.locator(`[data-machine-part=${part}][aria-current=page]`).waitFor();
      }
      // The fixed main area keeps Back's reading position, while a fresh native hash link still opens at the top.
      phase = 'open Appearance shell';
      await page.goto(`${origin}/#/settings/appearance`);
      const settings = page.locator('[data-settings-section=appearance]'); await settings.waitFor();
      phase = 'wait for Appearance controls'; await page.locator('[data-settings-corners]').waitFor();
      await page.evaluate(() => document.fonts.ready);
      await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
      const available = await page.locator('.page-frame main').evaluate(el => el.scrollHeight - el.clientHeight);
      if (available < 64) throw Error(`Settings needs a meaningful reading position at ${width}px (scroll range ${available})`);
      const target = Math.min(480, available);
      phase = 'scroll Appearance';
      // Mobile WebKit cannot send a mouse wheel. Exercise the same real scroll container and scroll events there.
      if (browser.browserType().name() === 'webkit') await page.locator('.page-frame main').evaluate((el, top) => el.scrollBy({ top, behavior: 'instant' }), target);
      else { await page.mouse.move(width / 2, 200); await page.mouse.wheel(0, target); }
      await page.waitForFunction(top => document.querySelector('.page-frame main').scrollTop >= top - 1, target);
      const reading = await page.locator('.page-frame main').evaluate(el => el.scrollTop);
      phase = 'open Settings list'; await page.locator('header button.phone-iconbtn').first().tap(); await page.locator('[data-settings-list]').waitFor();
      phase = 'Back to Appearance'; await page.goBack(); await settings.waitFor();
      await page.waitForFunction(top => Math.abs(document.querySelector('.page-frame main').scrollTop - top) < 1, reading);
      phase = 'Forward to Settings list'; await page.goForward(); await page.locator('[data-settings-list]').waitFor();
      phase = 'fresh Appearance link'; await page.locator('a[href="#/settings/appearance"]').tap(); await settings.waitFor();
      if (await page.locator('.page-frame main').evaluate(el => el.scrollTop) !== 0) throw Error('A fresh native link reused a Back position');
    } catch (error) {
      const state = probe && !probe.isClosed() ? await probe.evaluate(() => {
        const main = document.querySelector('.page-frame main'), corners = document.querySelector('[data-settings-corners]');
        return { hash: location.hash, lang: document.documentElement.lang, theme: document.documentElement.dataset.theme,
          titles: [...document.querySelectorAll('h1,h2')].slice(0, 5).map(el => el.textContent),
          main: main && { rect: main.getBoundingClientRect().toJSON(), scroll: main.scrollTop, height: main.scrollHeight },
          parts: [...document.querySelectorAll('[data-machine-part]')].map(el => ({ part: el.getAttribute('data-machine-part'), rect: el.getBoundingClientRect().toJSON() })),
          settingsList: !!document.querySelector('[data-settings-list]'), section: document.querySelector('[data-settings-section]')?.getAttribute('data-settings-section'),
          corners: corners && { rect: corners.getBoundingClientRect().toJSON(), visibility: getComputedStyle(corners).visibility },
          sectionText: document.querySelector('[data-settings-section]')?.textContent?.slice(0, 600) };
      }).catch(() => undefined) : undefined;
      throw new Error(`phone notices ${width}/${theme} at ${phase}: ${String(error).replace(/\s+/g, ' ')}; ${JSON.stringify(state)}`);
    } finally { await context.close(); }
  }
  if (cases.length !== 20) throw Error('Not all phone notice destinations were reached');
}
