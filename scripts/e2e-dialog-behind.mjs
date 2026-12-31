// t-18067. While any dialog or sheet is open the page behind takes nothing: no press, no hover, no wheel. After the last one closed it
// takes everything again. Dialogs opened one from another, closed in either order, and a press already begun when one opens. The app's
// root has a `pointer-events` of its own (design/parts/base.css), so what keeps the page still is the overlay each dialog lies on.
//
//   PW_DIR=<dir with node_modules/playwright-core> CHROME=<browser> node scripts/e2e-dialog-behind.mjs   (E2E_ENGINE=webkit WEBKIT=<MiniBrowser>)
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { serveBuild } from './vite-server.mjs';
import { launchWebKit } from './webkit-home.mjs';

const fixture = `
import { useState } from 'react';
import { createRoot } from 'react-dom/client';
import * as Dialog from '@radix-ui/react-dialog';
import './design/app.css';
import './phone/phone.css';
import { AskDialog } from './components/AskDialog';
import { PhoneSheet } from './components/AgentSheet';

const heard = window.heard = [];
const tell = e => heard.push(e.type);
// 'nested' opens a question from inside a dialog, as the task's own dialog does; the others lie beside each other in the page.
function Page() {
  const [open, setOpen] = useState([]);
  window.show = setOpen;
  const close = name => setOpen(all => all.filter(x => x !== name));
  const ask = name => <AskDialog question={name} action="Yes" onYes={() => {}} onClose={() => close(name)} />;
  return <>
    <button id="behind" style={{ position: 'fixed', inset: 0 }} onClick={tell} onPointerDown={tell} onPointerEnter={tell} onPointerMove={tell}>behind</button>
    <div id="long" style={{ position: 'fixed', insetInline: 0, top: 0, height: 120, overflow: 'auto' }} onScroll={tell} onClick={tell} onPointerMove={tell}><div style={{ height: 4000 }}>long</div></div>
    {open.includes('first') && ask('first')}
    {open.includes('second') && ask('second')}
    {open.includes('sheet') && <PhoneSheet title="sheet" shownTitle onClose={() => close('sheet')}><button type="button">in it</button></PhoneSheet>}
    {open.includes('outer') && <Dialog.Root open onOpenChange={o => { if (!o) close('outer'); }}><Dialog.Portal>
      <Dialog.Overlay className="kit-overlay" />
      <Dialog.Content className="kit-dialog" aria-describedby={undefined}><Dialog.Title>outer</Dialog.Title>{open.includes('nested') && ask('nested')}</Dialog.Content>
    </Dialog.Portal></Dialog.Root>}
  </>;
}
createRoot(document.getElementById('root')).render(<Page />);
`;

let failed = false;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed = true; };
const playwright = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const webkit = process.env.E2E_ENGINE === 'webkit';
const server = await serveBuild({ name: 'dialog-behind', source: fixture, tsx: true });
let browser;
try {
  browser = webkit ? await launchWebKit(playwright)
    : await playwright.chromium.launch({ executablePath: process.env.CHROME, args: ['--no-sandbox'] });
  for (const [width, height] of [[1280, 800], [390, 844]]) {
    const page = await browser.newPage({ viewport: { width, height } });
    const errors = [];
    page.on('pageerror', (e) => errors.push(e.message));
    await page.goto(`http://127.0.0.1:${server.port}/__dialog-behind.html`);
    await page.waitForFunction(() => !!window.show);
    const show = async (...names) => {
      await page.evaluate((x) => window.show(x), names);
      await page.waitForFunction((n) => document.querySelectorAll('[role=dialog], [role=alertdialog]').length === n, names.length);
    };
    // How many of a grid of places over the whole window belong to the page behind.
    const inReach = () => page.evaluate(() => {
      const root = document.getElementById('root');
      let n = 0;
      for (let x = 0; x < 12; x += 1) for (let y = 0; y < 12; y += 1) if (root.contains(document.elementFromPoint((x + 0.5) * innerWidth / 12, (y + 0.5) * innerHeight / 12))) n += 1;
      return n;
    });
    const heard = () => page.evaluate(() => window.heard.splice(0));
    // Moves and wheels over the page's edges, where no dialog lies. A press there would close the dialog, so it is a scene of its own.
    const tryPage = async () => {
      for (const [x, y] of [[4, 60], [width - 5, 60], [4, 200], [width - 5, 100]]) { await page.mouse.move(x, y); await page.mouse.wheel(0, 300); }
      await page.waitForTimeout(150);
      return { places: await inReach(), heard: await heard() };
    };
    const still = async (what) => {
      const got = await tryPage();
      check(got.places === 0 && got.heard.length === 0, `${width}: ${what}: the page behind takes nothing ${JSON.stringify(got)}`);
    };
    const free = async (what) => {
      await page.mouse.move(width / 2, 300);
      await heard();
      await page.mouse.click(width / 2, height / 2);
      await page.mouse.move(width / 2, 60);
      await page.mouse.wheel(0, 300);
      await page.waitForTimeout(250);
      const got = await heard();
      const body = await page.evaluate(() => [document.body.style.pointerEvents, getComputedStyle(document.getElementById('root')).pointerEvents]);
      check(await inReach() === 144 && ['click', 'pointermove', 'scroll'].every((x) => got.includes(x)) && body[0] !== 'none' && body[1] === 'auto',
        `${width}: ${what}: the page takes all again ${JSON.stringify({ heard: [...new Set(got)], body })}`);
    };

    await free('before any dialog');
    for (const [a, b] of [['first', 'second'], ['outer', 'nested'], ['first', 'sheet'], ['sheet', 'first']]) {
      await page.mouse.move(width - 5, height - 5);
      await show(a);
      await heard();
      await still(`${a} open`);
      const said = await page.evaluate(() => [getComputedStyle(document.body).pointerEvents, getComputedStyle(document.getElementById('root')).pointerEvents]);
      check(said[0] === 'none' && said[1] === 'auto', `${width}: ${a}: the body's word does not reach the page ${JSON.stringify(said)}`);
      await show(a, b);
      await still(`${b} over ${a}`);
      await show(a);
      await still(`${b} closed again, ${a} open`);
      await show();
      await free(`${b}, then ${a} closed`);
      if (b === 'nested') continue; // it cannot outlive the dialog it lies in
      await show(a, b);
      await show(b);
      await heard();
      await still(`${a} closed first, ${b} open`);
      await show();
      await free(`${a}, then ${b} closed`);
    }
    // A press on the edge, outside the dialog, closes it and is not a press on the page.
    await show('first');
    await heard();
    await page.mouse.click(4, height - 5);
    const outside = await heard();
    check(!outside.includes('click') && !outside.includes('pointerdown'), `${width}: a press beside the dialog does not reach the page ${JSON.stringify(outside)}`);
    await show();
    // A press begun on the page before the dialog opens, and let go over it.
    await page.mouse.move(4, 300);
    await page.mouse.down();
    await show('first');
    await heard();
    await page.mouse.move(8, 340, { steps: 4 });
    await page.mouse.up();
    const begun = await heard();
    check(!begun.includes('click') && !begun.includes('pointermove'), `${width}: a press begun before the dialog does not end on the page ${JSON.stringify(begun)}`);
    await show();
    await free('at the end');
    check(errors.length === 0, `${width}: no error on the page ${JSON.stringify(errors)}`);
    await page.close();
  }
} finally {
  await browser?.close();
  await server.close();
}
process.exit(failed ? 1 : 0);
