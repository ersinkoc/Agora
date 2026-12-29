// The top bar's ⋯ and its rows.
import { useState, type ReactNode } from 'react';
import { t } from '../i18n';
import type { AgentTileModel } from '../model';
import { visible } from '../net/hidden';
import { Icon, type IconName } from '../components/Icon';
import { MORE_ROWS, waitingElsewhere } from '../net/openUrl';
import type { ToolPanel } from '../net/paneTools';
import { Menu, type MenuItem } from '../layout/Menu';
import { GLOBAL_PANEL_COMMANDS, TOOL_PANELS, panelAvailable, type PreviewState } from '../layout/panels';
import type { PlaceId } from './place';

// The tools' and panels' icons in the menus (t-3977), as the palette draws them (keys/commands.ts).
const TOOL_MENU_ICON: Record<(typeof TOOL_PANELS)[number], IconName> = { terminal: 'terminal', changes: 'diff', files: 'files', manager: 'folder' };
const PANEL_MENU_ICON: Partial<Record<string, IconName>> = { fleet: 'home', approvals: 'bell', tasks: 'board', messages: 'chat', usage: 'gauge', preview: 'monitor', map: 'map', theme: 'palette' };
/** The tools' rows, then the panels' (the preview's only where this window may show one): ⋯'s Tools, and the + of a tab group. */
export const toolRows = (preview: boolean, openTool: (panel: ToolPanel) => void, showPanel: (panel: string) => void): MenuItem[] => [
  ...TOOL_PANELS.map((p) => ({ label: t(`palette-open-${p}`), icon: TOOL_MENU_ICON[p], command: `tool.${p}`, run: () => openTool(p) })),
  ...GLOBAL_PANEL_COMMANDS.filter(({ id }) => panelAvailable(id, preview))
    .map(({ id, label }, i) => ({ label: t(label), icon: PANEL_MENU_ICON[id] ?? 'layout', command: `panel.${id}`, divider: i === 0, run: () => showPanel(id) })),
];

/** The top bar's More (⋯): Preview, the addresses agents asked to open, Layout, Tools and the theme (ADR-0024 Amendment D move 3). */
function TopMore({ items, preview, open, onOpen }: { items: () => MenuItem[]; preview?: boolean; open?: boolean; onOpen?: () => void }) {
  // The dot: a preview suggestion the Preview pane has not shown yet (ADR-0088 Amendment B, t-10930), or an address an agent not on
  // screen asked to open that More has not listed yet (ADR-0196 (C), t-11453); said in the button's name too, both counted as one name.
  const label = preview && open ? t('shell-top-more-new-both') : preview ? t('shell-top-more-new-preview') : open ? t('shell-top-more-new-open') : t('shell-top-more');
  return <Menu label={label} items={items} className="ide-iconbtn" onOpen={onOpen}>
    <Icon name="more" />{(preview || open) && <span className="ide-iconbtn__dot" {...(preview ? { 'data-preview-unseen': '' } : {})} {...(open ? { 'data-open-new': '' } : {})} aria-hidden />}
  </Menu>;
}

/** The ⋯ of the top bar, with the rows of now. `drawnHere`: the agents on screen, whose addresses to open are said in their panes. */
export function useTopMore({ agents, previews, drawnHere, onOpen, goPlace, showPanel, layoutItems, toolItems, onTheme }: {
  agents: readonly AgentTileModel[];
  previews?: { state: PreviewState };
  drawnHere: ReadonlySet<string>;
  onOpen: (agentId: string) => void;
  goPlace: (place: PlaceId) => void;
  showPanel: (panel: string) => void;
  layoutItems: () => MenuItem[];
  toolItems: () => MenuItem[];
  onTheme: () => void;
}): ReactNode {
  // A tool, a preset or the preview opens in the panes, and the panes are the Agents place: go there first.
  const inAgents = (items: MenuItem[]): MenuItem[] => items.map((item) => ({
    ...item, ...(item.run ? { run: () => { goPlace('agents'); item.run?.(); } } : {}), ...(item.items ? { items: inAgents(item.items) } : {}),
  }));
  const showPreview = () => { goPlace('agents'); showPanel('preview'); };
  // ADR-0196 (C): an address an agent the window does not show asked to open. More lists the agent, newest first, and its row brings the
  // agent, where the pane's line has Open; the menu never opens an address itself.
  const elsewhere = waitingElsewhere(previews?.state.offers ?? [], drawnHere);
  // The dot means new: an offer More has listed (the menu was opened while it waited) no longer lights it; the row stays while it lives.
  const offerKey = (o: { agentId: string; offerId: string }) => `${o.agentId}\n${o.offerId}`;
  const [offersListed, setOffersListed] = useState<ReadonlySet<string>>(() => new Set());
  const newOffer = elsewhere.some((o) => !offersListed.has(offerKey(o)));
  const listOffers = () => { if (newOffer) setOffersListed(new Set(elsewhere.map(offerKey))); };
  // A row is the agent's name, and its host as the muted hint, cut short first (a sentence would lose its verb to the cut in Turkish). The
  // host is plain ASCII (the machine refuses any other, agora-node open_url.rs). The whole sentence is the row's title and name.
  const offerRows: MenuItem[] = elsewhere.slice(0, MORE_ROWS).map((o) => {
    const name = visible(agents.find((a) => a.id === o.agentId)?.name ?? o.agentId);
    return {
      label: name, hint: o.host, hintFirst: true, title: t('open-url-more-row', { agent: name, address: o.host }), icon: 'globe' as const,
      run: () => onOpen(o.agentId),
    };
  });
  // The agents past the rows: one row that counts them and opens the Agents place.
  const offersPast = elsewhere.length - offerRows.length;
  if (offersPast > 0) offerRows.push({ id: 'more-rest', label: t('open-url-more-rest', { count: offersPast }), icon: 'agents', run: () => goPlace('agents') });
  const moreItems = (): MenuItem[] => {
    // t-4268 (the t-4232 gap audit): More is always there with Preview and Layout. ADR-0024 Amendment D move 3 (the maintainer's "evet",
    // 2026-12-20): Tools ▾ and the theme button left the top bar for More, with the same rows, commands and keys, at every width.
    // The map, Settings and Machines are places of the icon bar, so neither the bar nor More repeats them. Retry is not here (t-5390):
    // while the link is down it is offered once, in the offline banner of Home or of the Agents list.
    return [
      ...(previews ? [{ label: t('preview-panel'), icon: 'monitor' as const, command: 'panel.preview', run: showPreview, ...(previews.state.unseen ? { hint: t('preview-suggestion-new') } : {}) }] : []),
      ...offerRows,
      { label: t('layout-menu'), icon: 'layout', items: inAgents(layoutItems()) },
      { label: t('layout-tools'), icon: 'terminal' as const, items: inAgents(toolItems()) },
      { label: t('theme-chooser-open'), icon: 'palette' as const, run: onTheme },
    ];
  };
  return <TopMore items={moreItems} preview={!!previews?.state.unseen} open={newOffer} onOpen={listOffers} />;
}
