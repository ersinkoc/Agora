import assert from 'node:assert/strict';

export async function openConversation({ page, origin }, id, lang, width) {
  const split = width === 'pane';
  if (split) width = 1440;
  await page.setViewportSize({ width, height: width === 1440 ? 900 : 844 });
  await page.evaluate(lang => {
    localStorage.setItem('ui.language', lang);
    localStorage.setItem('agora.attention.mode', 'off');
  }, lang);
  if (split) {
    // Written as the next page starts: the page open now puts a new agent in its empty pane and saves that, which can come after a write
    // made from here. It is written again at every later load of this page; the last call's layout wins.
    await page.addInitScript(agent => {
      localStorage.setItem('agora.workspace.v1', JSON.stringify({
        version: 1, layout: { version: 1, root: { type: 'split', direction: 'row', ratios: [0.648, 0.352], children: [
          { type: 'pane', id: 'p1', panel: 'agent', bind: { agent } },
          { type: 'pane', id: 'p2', panel: 'empty' },
        ] } }, focus: 'p1', touched: true,
      }));
      localStorage.setItem('agora.shell.place', 'agents');
    }, 'laptop/' + id);
  }
  const route = split ? '#/agents' : '#/agent/' + encodeURIComponent('laptop/' + id);
  await page.goto(origin + '/?guard=' + lang + (split ? 'pane' + id : width) + route);
  await page.locator('form textarea').first().waitFor();
  await page.evaluate(() => document.fonts.ready);
  if (split) {
    const pane = page.locator('[data-pane]').filter({ has: page.locator('form textarea') });
    const { width } = await pane.boundingBox();
    console.log('desktop pane', width);
    assert.ok(Math.abs(width - 476) <= 12, 'narrow desktop pane');
  }
}
