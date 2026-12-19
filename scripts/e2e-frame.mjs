// t-3703: which frame a test window draws, the window shell or the old one, chosen with AGORA_E2E_FRAME=shell|old (unset keeps the app's
// default, the shell). Under the shell the window opens on the Agents place, the agent list beside the panes, which is what the scripts
// written for the old frame look for. A choice already in the page's storage is kept, so a place the script goes to survives a reload.
export const E2E_FRAME = process.env.AGORA_E2E_FRAME === 'shell' || process.env.AGORA_E2E_FRAME === 'old' ? process.env.AGORA_E2E_FRAME : undefined;

export async function chooseFrame(context, frame = E2E_FRAME) {
  await context.addInitScript((frame) => {
    try {
      if (frame && localStorage.getItem('agora.shell') === null) localStorage.setItem('agora.shell', frame === 'shell' ? 'on' : 'off');
      // The shell, chosen or the default, starts on Agents (the old frame never reads the place).
      if (frame !== 'old' && localStorage.getItem('agora.shell.place') === null) localStorage.setItem('agora.shell.place', 'agents');
    } catch { /* the default then */ }
  }, frame ?? null);
}

/** Whether the window draws the shell (its icon bar of places), once either frame is on the page. A window under 700 px is the phone's
 *  (`.phone`), which draws neither frame: it is no shell, so `goPlace` there returns at once instead of waiting 30 s for a marker. */
export async function shellShown(page) {
  await page.locator('.ide, nav.shell-bar, .phone').first().waitFor({ timeout: 30000 });
  return (await page.locator('nav.shell-bar').count()) > 0;
}

/** Under the shell, go to a place by its icon in the bar (its name starts the button's label: "Agents, 3"); the old frame stays. A click on
 *  the place already shown folds its second area, so that click is made only to unfold it. */
export async function goPlace(page, name) {
  if (!(await shellShown(page))) return;
  const icon = page.locator('nav.shell-bar').getByRole('button', { name: new RegExp(`^${name}\\b`) });
  const here = (await icon.getAttribute('aria-current')) === 'page';
  if (!here || (await icon.getAttribute('aria-expanded')) === 'false') await icon.click();
  // A project opens on its Overview (ADR-0024 Amendment C, S4); the scripts that go to Projects mean its tasks.
  if (name === 'Projects') await openProjectTab(page, 'columns');
}

/** Opens one of the shown project's tabs (`columns` is Tasks, `overview`, `workspaces`, `changes`, `flow`, `team`, `github`, `settings`) when the
 *  window has the tab bar; the phone's frame and a window with no project have none. */
export async function openProjectTab(page, id) {
  const tab = page.locator(`main [data-project-view="${id}"]`).first();
  if (!(await tab.waitFor({ timeout: 4000 }).then(() => true, () => false))) return;
  if ((await tab.getAttribute('aria-current')) !== 'page') await tab.click();
}

/** Opens the Layout menu: the old frame's title bar button, or under the shell the Layout row of the top bar's More (⋯) menu, a submenu
 *  (t-4268: the top bar no longer has its own Layout button). */
export async function openLayout(page) {
  if (!(await shellShown(page))) { await page.getByRole('button', { name: 'Layout', exact: true }).click(); return; }
  await page.locator('.shell-top__more').getByRole('button', { name: 'More', exact: true }).click();
  await page.getByRole('menuitem', { name: 'Layout', exact: true }).click();
}

/** Opens the 3D Office: the old frame's map button, or under the shell the Office place in the icon bar (t-4268: the top bar no longer
 *  repeats it). */
export async function openOffice(page) {
  if (await shellShown(page)) await goPlace(page, 'Office');
  else await page.getByRole('button', { name: 'Map and 3D Office' }).first().click();
}
