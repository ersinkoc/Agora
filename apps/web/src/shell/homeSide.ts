// ADR-0024 Amendment D, move 2 (the maintainer's "evet", 2026-12-20): on Home the right sidebar's tab strip becomes a quiet
// "Changes · Finished" column, and the other subjects stay one click away behind the top bar's panel icon. Pure, so it is tested
// without a page.

/** How Home's right sidebar is drawn while it is open: the quiet column, or today's subjects with their tab strip. Every other place
 *  keeps its tabs. */
export type SideForm = 'quiet' | 'tabs';
export function sideForm(place: string, tabsAsked: boolean): SideForm {
  return place === 'home' && !tabsAsked ? 'quiet' : 'tabs';
}

/** The top bar's panel icon on Home walks three steps, each one click: folded → the quiet column → the tabs → folded. Elsewhere it opens
 *  and folds the sidebar, as before. `tabs` is whether the tabs are asked for after the click. */
export function panelClick(place: string, shown: boolean, tabsAsked: boolean): { open: boolean; tabs: boolean } {
  if (place !== 'home') return { open: !shown, tabs: tabsAsked };
  if (!shown) return { open: true, tabs: false };
  if (sideForm(place, tabsAsked) === 'quiet') return { open: true, tabs: true };
  return { open: false, tabs: false };
}

/** Whether Home's "Finished or failed" agents are in the quiet column, so the main area leaves that group out. Whenever the column is
 *  not drawn (folded, folded for room, the tabs asked for, another place) the group is back in the main area: it never goes. */
export function endedInSide(place: string, shown: boolean, tabsAsked: boolean): boolean {
  return shown && sideForm(place, tabsAsked) === 'quiet';
}
