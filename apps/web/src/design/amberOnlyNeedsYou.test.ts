import { readdirSync, readFileSync } from 'node:fs';
import { join, relative } from 'node:path';
import { describe, expect, it } from 'vitest';

// Amber means only "needs you", plus the quota warning sign (ADR-0102; visual-language.md §2). Errors, deletions, risky choices and
// destructive confirmations are the danger red (`text-danger`, `border-danger`, `bg-danger`), change counts and other facts are neutral
// tags, an offline machine is the idle grey. This test finds every use of the amber token or its classes in the web source and allows it
// only in the files below, each with how many uses it holds and why. A new amber use anywhere fails here: if it really is "needs you" (or
// the quota sign), add it to the list with its reason; otherwise pick the role that says what it means.
// The kit's amber tone is the word `needs` (`<Pill tone="needs">`, `kit-tone-${…}`), and a tone can come out of a table or a branch
// (`{ 'needs-you': 'needs' }`, `x ? 'needs' : …`) as well as a prop, so every quoted needs (any quote) counts (#1082): no table can hide one. The
// rail's Needs you tab has the same id, `'needs'`; the files that name that tab are listed apart, in TAB_ID, with their own counts.
const AMBER =
  /\b(?:text|bg|border|ring|fill|stroke|outline|from|to|via|shadow|divide|decoration|caret|accent)-needs-you\b|--(?:state|color)-needs-you\b|\b(?:tint|line)-needs\b|\bkit-tone-needs\b|\bphone-card--needs\b|\btone(?:=["']|=\{[^}\n]*['"]|:\s*['"])needs['"]|(['"`])needs?\1|--(?:needs-fill|on-needs)\b|\bkit-btn--need\b/g;

const ALLOWED: Record<string, { uses: number; why: string }> = {
  'components/agentTree.css': { uses: 1, why: 'the folded family summary counts only descendants actually waiting for the person, never working or idle helpers (t-17931)' },
  'components/agentViews.css': { uses: 5, why: 'an agent that needs the person in the Agents list: its state word and its card\'s edge; and a context nearly full, its figure alone in Detailed, Tiles and the Table (t-15603)' },
  'components/cardThemes.css': { uses: 2, why: 'the state stripe and request on a card waiting for the person, and the same request on its back' },
  'office/office.css': { uses: 17, why: 'waiting agents and their timers, the machine and floor waiting badges, the request card, Answer and the phone waiting summary' },
  'components/kit/Button.tsx': { uses: 1, why: 'the answer variant' },
  'design/tokens.css': { uses: 5, why: 'the token itself, Dark and Light' },
  'flows/flow.ts': { uses: 3, why: 'a card waiting in a flow for the person: its Review decision (asked, or waited for with the report handed in) or a Go on? (t-6005, ADR-0169)' },
  'flows/FlowEditor.tsx': { uses: 1, why: 'a text with comments: the first change to its steps waits for the owner to say Change anyway (t-6175)' },
  'flows/FlowBoard.tsx': { uses: 3, why: 'a flow paused at its limits, which waits for the person to set it up again: its tone and its icon (t-6005), and the icon of the line that names several flows, one of them paused (t-11088)' },
  'flows/flows.css': { uses: 12, why: 'the place marker and count of tasks awaiting the person (t-17561), the flow step and run line that wait for the person, the line of a paused flow (its tint and hairline), and the notes of Set up a flow the person must act on (t-6005); a running flow at a limit, as the quota warning: its facts, its bar and "Limit reached" (t-6579)' },
  'flows/SetupFlow.tsx': { uses: 7, why: 'what the owner must settle before Start flow: a flow it replaces (or, where the board takes one, every flow it ends, t-11088), a part nobody runs, the reason beside Start flow (t-6005), a flow changed after Set up opened (t-13563) and an earlier flow sent before a lost link that is now in force while newer words wait (F518993)' },
  'design/parts/base.css': { uses: 13, why: 'the utility and its Tailwind colour, its tint and hairline, the muted syntax colours mixed from the theme (content, like the diff), and the theme floor that keeps "needs you" out of a theme\'s regions and fonts (ADR-0113)' },
  'design/parts/home.css': { uses: 3, why: 'the needs-you tile (its tint and hairline) and the map\'s ring of an agent that needs you (ADR-0129)' },
  'design/parts/kit.css': { uses: 23, why: 'the answer button, the high capacity meter (Amendment E), the kit tone, the state mark, a list group\'s count of what needs you (ListGroup, ADR-0024 Amendment C), the avatar dot, and the theme floor that keeps "needs you" out of a theme\'s state display (ADR-0113)' },
  'design/parts/machines.css': { uses: 1, why: 'a disk running low (ADR-0136)' },
  'shell/MachinesList.tsx': { uses: 1, why: 'the existing low-disk warning in the All list, using the same ADR-0136 threshold' },
  'design/parts/agentHeader.css': { uses: 1, why: 'the context meter and its percentage at the quota warning threshold' },
  'design/parts/panes.css': { uses: 7, why: 'the rail alert badge, the terminal bell and the count on an agent\'s Tasks view while a report waits for the person (t-15999)' },
  'components/BoardCard.tsx': { uses: 1, why: 'a card whose agent waits on the person: its frame and its Review button (t-16326)' },
  'design/parts/board.css': { uses: 1, why: 'the frame of a card whose agent waits on the person (t-16326)' },
  'components/kit/KitGallery.tsx': { uses: 5, why: 'the gallery shows the Allow answer, the Needs you stat tile and request callout' },
  'components/FleetConsole.tsx': { uses: 2, why: 'the Needs you stat tile and the Needs you count (its request cards are ApprovalRequest)' },
  'components/FlowEndCard.tsx': { uses: 3, why: 'the Needs you word that a flow of the owner\'s ends soon or has ended: its icon, and its ground once tasks wait in an ended one (t-15686)' },
  'components/GiveRefusedCard.tsx': { uses: 1, why: 'the Needs you notice of a give that waits for the owner\'s OK to type (ADR-0155 Amendment B)' },
  'components/AttentionLayer.tsx': { uses: 1, why: 'the attention toast (the dialog is ApprovalRequest)' },
  'components/AgentTasks.tsx': { uses: 1, why: 'the group of an agent\'s cards that wait for the person\'s decision (t-15999)' },
  'components/AskTimes.tsx': { uses: 1, why: 'the last minute a request waiting on the person has left, under its card\'s title and at its Needs you row\'s end (t-4156)' },
  'shell/NeedsRequest.tsx': { uses: 1, why: 'the last minute a request waiting on the person has left, beside its title on Needs you\'s page (t-4418)' },
  'components/ApprovalRequest.tsx': { uses: 1, why: 'the one approval request component (redesign PR 4): every request waiting on the person, starts and switches included (PR 5)' },
  'components/PauseAgents.tsx': { uses: 1, why: 'an agent of a pause whose open question waits on the person (ADR-0210)' },
  'components/JoinAgain.tsx': { uses: 1, why: "a machine whose certificate ended: the owner must join it again (anyone else sees it in the neutral tone) (t-6183)" },
  'components/TrustHint.tsx': { uses: 1, why: 'the short line on a waiting request asking the person to trust this browser on the machine (t-6194)' },
  'components/kit/Pill.tsx': { uses: 2, why: "the kit's Tone type and its one state-to-tone table (Needs you is amber), which every status pill and mark uses" },
  'components/kit/ListParts.tsx': { uses: 3, why: 'ListGroup\'s `needs` tone, for the one group that is what needs the person (Home\'s Needs you, ADR-0024 Amendment C): its comment, its type and where it picks the class' },
  'components/kit/Callout.tsx': { uses: 3, why: 'the callout tone of a request that waits on the person, its kit tone, and the comment that says so' },
  'themes/tints.ts': { uses: 1, why: 'the needs tint among the tint roles the theme mixes' },
  'components/ChatEntry.tsx': { uses: 3, why: 'a tool group whose agent waits on the person, and a pending permission in the chat' },
  'components/SessionBar.tsx': { uses: 1, why: "the note to answer the request first (the Needs you pill takes the kit's state tone, redesign PR 12)" },
  'components/Inspector.tsx': { uses: 1, why: 'the Needs you list in the side panel' },
  'layout/TabStrip.tsx': { uses: 1, why: 'the dot on a tab whose agent needs you' },
  'layout/Workspace.tsx': { uses: 1, why: "the top ring of a pane whose agent needs you" },
  'phone/PhoneRequests.tsx': { uses: 4, why: 'the count of the bar while one writes, when it is one line (t-19410), the needs tone of a request folded to one line, the kind\'s icon of the request in the bar where it stands above the title (t-19310), and the count of the bar for a request on an agent\'s screen (the Needs you count on the bottom bar is phone.css\'s badge since S7a, t-11055; request cards are ApprovalRequest)' },
  'phone/phone.css': { uses: 9, why: 'the needs tint and hairline of an agent that waits, the hairline of the start and switch frames, a request folded to one line on an agent (its tint, hairline and icon), and the count on Needs you in the bottom bar (t-4269)' },
  'pages/DevicePage.tsx': { uses: 1, why: 'Settings: another device of yours waiting for your approval (redesign PR 8)' },
  'shell/places/usage/usage.css': { uses: 2, why: 'the Usage place: a plan window or context meter and its percentage from 80 % (the quota warning, as the plan limits elsewhere; t-3703)' },
  'shell/places/settings/settings.css': { uses: 1, why: "the Settings place's mark on Devices and trust while another device of yours waits for your approval (t-3703)" },
  'components/NetworkView.tsx': { uses: 2, why: 'My machines: the Needs you count in the original hub strip and compact phone summary, and the same ADR-0136 low-disk warning in that summary' },
  'components/MachineGauges.tsx': { uses: 4, why: 'a disk running low needs you (ADR-0136): its words on the machine card, its line and the callout tone in Home\'s Needs you, and the warning sign of the window shell\'s one-line disk warning on Home (t-4241)' },
  'components/PairRequest.tsx': { uses: 1, why: 'a request to join that waits on the owner: the needs tone of its card (redesign PR 9)' },
  'net/quotaView.ts': { uses: 2, why: 'the state of a plan limit that is nearly used up, as the chip and the rings say it: its type and where it is picked' },
  'components/quotaRings.css': { uses: 1, why: 'the plan limit ring from 80 percent, in the quota meter family' },
  'components/Quota.tsx': { uses: 11, why: 'the quota warning sign (triangle and percentage)' },
  'components/sessionChoice.ts': { uses: 2, why: 'the context meter at 80 % or more, the quota warning sign family' },
  'shell/place.ts': { uses: 2, why: "a place badge's needs-you tone, in its type and its comment (t-3703)" },
  'shell/places.tsx': { uses: 1, why: "Home's badge tone: it carries Needs you's count (t-3703; t-11053)" },
  'shell/projectOverview.tsx': { uses: 1, why: "a project's Overview: the Needs you tile is the only tinted one (ADR-0024 Amendment C, S4)" },
  'shell/Shell.tsx': { uses: 1, why: "the icon bar draws a needs-you place's badge amber (t-3703)" },
  'shell/HomeQueue.tsx': { uses: 3, why: "Home's queue (t-11053): its Needs you group's count, and the bell and the machine of a request or a join whose asker the window does not know" },
  'shell/shell.css': { uses: 14, why: "the agents that wait for the person in the ring of agents and in its list (t-17929), the focused agent's context ring at 80 % or more, as the context meter's (t-15766), the request card's warm tone (Nightfall N2e-2), the status line's \"N need you\" dot and its halo (Nightfall N2c), the Needs you badge and its one pulse for a new request, Usage's plan-near-its-limit mark and the status line's plan warning (the quota sign), a waiting agent's dot (t-3703), the status line's \"N need you\" fact (t-3977), and a disk running low in the machine health view (ADR-0136, #1280)" },
};

// Not amber: the rail's Needs you tab, whose id is the word `'needs'` too. Each file's count is exact, so a tone added beside a tab id fails
// here as any other would.
const TAB_ID: Record<string, { uses: number; why: string }> = {
  'components/rail.ts': { uses: 4, why: "the tab id: in the RailTab type, the tab's entry in the sidebar, the fallback tab and the tab order" },
  'components/Inspector.tsx': { uses: 4, why: 'the tab id: opening the Needs you tab and showing its list and the figures under it (t-15766); no move to it while it is left out (t-5470)' },
  'components/Console.tsx': { uses: 4, why: 'the tab id: the first tab, and the tab left out on Home (t-5470, t-11053); Review opening it; the Office\'s "in the sidebar" line opening it (t-4478)' },
  'shell/BoardPlace.tsx': { uses: 2, why: "the side panel's Needs you view's tab, in the types of the views a place's main area draws and of their bodies (t-3703, S4)" },
  'shell/HomeQueue.tsx': { uses: 2, why: 'the word of a request or a join among Home\'s items (t-11053), and the side panel\'s Needs you list drawn as Home\'s every-request page (t-11691)' },
  'net/homeItem.ts': { uses: 5, why: 'the word of a request or a join among Home\'s items, its address part and its kind (t-11053); the every-request page\'s item and kind (t-11691)' },
  'layout/builtinPanels.tsx': { uses: 1, why: 'the tab id: the Needs you panel (approvals) draws that tab of the side panel' },
  'phone/phonePages.tsx': { uses: 1, why: "the phone's Needs you screen given to PhoneHome (t-4269)" },
  'net/placeAddress.ts': { uses: 3, why: 'the old and new address words: the old Needs you addresses and a request\'s address open Home (t-11050, t-11053)' },
  'demoNavigation.ts': { uses: 1, why: "the phone's Needs you screen in the demo (t-15863)" },
  'phone/nav.ts': { uses: 2, why: "the phone's Needs you screen: its kind in PhoneScreen and the address that opens it (t-4269)" },
  'phone/PhoneHome.tsx': { uses: 2, why: "the phone's Needs you address: the view's type, and that address drawn as Home with every request card unfolded (t-4269, t-11613)" },
};

const SRC = 'src';
const walk = (dir: string): string[] =>
  readdirSync(dir, { withFileTypes: true }).flatMap((e) => (e.isDirectory() ? walk(join(dir, e.name)) : [join(dir, e.name)]));
// Paths use `/` on every OS, and a Windows checkout's CRLF line ends do not change what matches.
const uses = (): Map<string, number> => {
  const found = new Map<string, number>();
  for (const path of walk(SRC)) {
    if (!/\.(tsx?|css)$/.test(path) || /\.test\.tsx?$/.test(path)) continue;
    const n = (readFileSync(path, 'utf8').replace(/\r\n/g, '\n').match(AMBER) ?? []).length;
    if (n > 0) found.set(relative(SRC, path).split(/[\\/]/).join('/'), n);
  }
  return found;
};

describe('amber means only "needs you" (ADR-0102)', () => {
  it('finds the amber token and its classes in every form a screen writes them', () => {
    expect(readFileSync(join(SRC, 'components/kit/KitGallery.tsx'), 'utf8')).toMatch(/<Callout tone="needs"[^\n]*<Button [^>]*variant="need">\{t\('approval-allow'\)\}/);
    const hits = (s: string) => s.match(AMBER)?.length ?? 0;
    expect(hits('className="m-0 text-needs-you"')).toBe(1);
    expect(hits("hover:bg-needs-you/10 border-needs-you/60 ring-1 ring-needs-you")).toBe(3);
    expect(hits('border: 1px solid var(--state-needs-you);')).toBe(1);
    expect(hits('bg-tint-needs kit-tone-needs phone-card--needs')).toBe(3);
    expect(hits('<Pill tone="needs">')).toBe(1);
    expect(hits("tone: 'needs'")).toBe(1);
    expect(hits("tone={f === 'needs-you' ? 'needs' : undefined} tone={'needs'}")).toBe(2);
    expect(hits('color: var(--color-needs-you); text-(--color-needs-you)')).toBe(2);
    // A tone out of a table, a branch or a list (#1082: SessionBar's Needs you pill was amber through a table this test could not see).
    expect(hits("const PILL: Record<UiState, Tone> = { working: 'working', 'needs-you': 'needs', idle: 'idle' };")).toBe(1);
    expect(hits("const tone = failed ? 'danger' : waiting ? \"needs\" : 'plain';")).toBe(1);
    expect(hits("const TONE = { needs: 'needs', info: 'accent' }; const ROLES = ['accent', 'needs'] as const;")).toBe(2);
    // The rail's tab id is the same word: it counts, and the files that name it are listed in TAB_ID.
    expect(hits("{ id: 'needs' }")).toBe(1);
    // Not amber: the state and its locale key, a CSS state modifier, the danger role, a word that only starts with needs.
    expect(hits('const tone = x ? `needs` : `plain`;')).toBe(1);
    expect(hits("state=\"needs-you\" t('state-needs-you') 'needs-you' text-danger state--needs 'needsReview'")).toBe(0);
  });

  it('is used only where something needs you or for the quota warning, and every listed use is still there', () => {
    // A file that names the rail's tab holds its listed tab ids first; whatever is left is amber.
    const found = new Map([...uses()].map(([f, n]) => [f, n - (TAB_ID[f]?.uses ?? 0)] as const));
    const tabs = Object.entries(TAB_ID).filter(([f]) => (found.get(f) ?? -Infinity) < 0 || !found.has(f)).map(([f, a]) => `${f}: listed ${a.uses}`);
    expect.soft(tabs, 'a file listed in TAB_ID names the tab fewer times: update its count').toEqual([]);
    for (const [f, n] of found) if (n <= 0) found.delete(f);
    const unlisted = [...found].filter(([f]) => !ALLOWED[f]).map(([f, n]) => `${f}: ${n}`);
    expect.soft(unlisted, 'amber outside the allowlist: use the danger role, a neutral tag or the idle grey').toEqual([]);
    const moved = Object.entries(ALLOWED).filter(([f, a]) => (found.get(f) ?? 0) !== a.uses).map(([f, a]) => `${f}: ${found.get(f) ?? 0} (listed ${a.uses})`);
    expect.soft(moved, 'an allowlisted file gained or lost an amber use: check it means "needs you", then update its count').toEqual([]);
  });
});
