// t-17861: a message sent before the person left the chat and came back, whose answer never comes because the link ended. Leaves the window in
// that chat with the line shown; the row's own step presses Send again. The frame with the words is dropped in the page, so the machine never
// gets the message and the row works on any agent of the walk.
export async function returnedMessage({ page, agent, words = 'LOST: sort the labels' }) {
  const go = hash => page.evaluate(h => { location.hash = h; }, hash);
  const box = page.locator('form textarea');
  // Connected again after a row before this one ended the link: a message is only sent over a live one. An agent's own page does not say
  // it, the window with the places does.
  await go('#/machines');
  await page.locator('.shell[data-link=live]').waitFor();
  // An agent's own page has no window around it. The window may show another text field: Team chat's, in the side panel an earlier row left.
  const chat = async () => { await go(agent); await page.locator('.shell').waitFor({ state: 'detached' }); await box.waitFor(); };
  await chat();
  await page.evaluate(words => {
    const send = WebSocket.prototype.send;
    window.__lostOn = undefined;
    WebSocket.prototype.send = function (data) {
      const bytes = data instanceof ArrayBuffer ? new Uint8Array(data) : ArrayBuffer.isView(data) ? new Uint8Array(data.buffer, data.byteOffset, data.byteLength) : undefined;
      if (bytes && new TextDecoder().decode(bytes).includes(words)) { WebSocket.prototype.send = send; window.__lostOn = this; return; }
      return send.call(this, data);
    };
  }, words);
  await box.fill(words);
  await page.locator('form [data-send]').click();
  await page.waitForFunction(() => window.__lostOn);
  await go('#/machines');
  await page.locator('.shell').waitFor();
  await chat();
  await box.fill('something else');
  await page.evaluate(() => window.__lostOn.close());
  await page.locator('[data-returned]').waitFor();
  if (await box.inputValue() !== 'something else') throw new Error('the line changed what was typed');
}
