// Open Agents the first time. Respect the place a script has chosen on a reload.
export async function chooseFrame(context) {
  await context.addInitScript(() => {
    try {
      if (localStorage.getItem('agora.shell.place') === null) localStorage.setItem('agora.shell.place', 'agents');
    } catch { /* the default then */ }
  });
}

/** Phones use their own navigation. */
export async function shellShown(page) {
  const frame = page.locator('nav.shell-bar, .phone'), full = page.locator('.focus-agent-head');
  await frame.or(full).first().waitFor({ timeout: 30000 });
  // An agent at full size takes the whole window, without the bar. A person leaves it by its first button, Back to Home (t-18084).
  if (!(await frame.count()) && await full.count()) { await full.getByRole('button').first().click(); await frame.first().waitFor({ timeout: 30000 }); }
  return (await page.locator('nav.shell-bar').count()) > 0;
}

/** Under the shell, go to a place by its icon in the bar (its name starts the button's label: "Agents, 3"). A click on
 *  the place already shown folds its second area, so that click is made only to unfold it. */
export async function goPlace(page, name) {
  if (!(await shellShown(page))) return;
  const icon = page.locator('nav.shell-bar').getByRole('button', { name: new RegExp(`^${name}\\b`) });
  const here = (await icon.getAttribute('aria-current')) === 'page';
  if (!here || (await icon.getAttribute('aria-expanded')) === 'false') await icon.click();
  // Scripts that go to Projects mean its Tasks tab. Opening it also adds a Back step if a different tab was shown.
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

/** Moves the card `title` of the board that is open to To do from its menu, as the owner does: an agent's new card starts in the Backlog,
 *  and a flow takes only what is in To do. */
export async function moveToDo(page, title) {
  const card = page.locator('[data-task-id]').filter({ hasText: title }).first();
  await card.waitFor({ timeout: 30000 });
  await card.click({ button: 'right' });
  const rows = page.locator('[role=menu] [role^=menuitem]');
  await rows.filter({ hasText: 'Move to' }).first().click();
  await rows.filter({ hasText: 'To do' }).first().click();
  await page.locator('[data-column="todo"] [data-task-id], [data-column="doing"] [data-task-id]').filter({ hasText: title }).first().waitFor({ timeout: 30000 });
}

/** Presses a button that answers (Allow, Deny, Accept, Return and the like) as a person does: one that has just come to its place, or was
 *  just moved, takes no press and says "Look again, then press." (t-18637), so it is pressed again a moment later. Twice at most (its first
 *  picture, and the scroll the driver makes), each with a line, so that a round's log can be counted. Always the very same button, from the
 *  first press on: `.first()` of a list that changed would be another request's, so a button replaced after a press is an error. */
export async function pressAnswer(button, how = 'click', options) {
  const page = button.page();
  const refused = () => page.evaluate(() => Number(document.querySelector('[data-answer-moved]')?.dataset.answerMoved ?? 0));
  const words = (await button.innerText(options).catch(() => '')).trim().replace(/\s+/g, ' ');
  let same = await button.elementHandle(options);
  for (let again = 0; ; again++) {
    const before = await refused();
    // Drawn anew before any press reached it: take the button as it is now. After a press only the very same one will do.
    for (let anew = 0; ; anew++) {
      try { await same[how](options); break; } catch (error) {
        if (again || anew === 2 || await same.evaluate((el) => el.isConnected).catch(() => false)) throw error;
        same = await button.elementHandle(options);
      }
    }
    if (await refused().catch(() => before) === before) return;
    if (again === 2) throw new Error(`the answer "${words}" was refused at three presses`);
    console.log(`note answer pressed again: ${words}, ${again + 1}`);
    await page.waitForTimeout(700);
    if (!await same.evaluate((el) => el.isConnected)) throw new Error(`the answer "${words}" was replaced before it could be pressed again`);
  }
}
