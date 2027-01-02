// The Agents list's View button (docs/ux/agent-cards.md section 8): it says the view's name, and its menu has each view with a small picture of
// it, the person's own design by its name, the way to all card designs, and how the groups' titles look (section 7).
import { useRef, useState, type CSSProperties } from 'react';
import { t } from '../i18n';
import { Menu, type MenuItem } from '../layout/Menu';
import type { GroupBy } from '../net/fleet';
import { chooseShownLook, LOOKS, LOOK_WORD, titleLook, useGroupTitles, type TitleLook } from '../net/groupTitles';
import { chooseListView, chooseWorkingDetail, useWorkingDetail, VIEWS, type ListView, type View } from '../net/listView';
import { visible } from '../net/view';
import { CardThemes, type PreviewSource } from './CardDesigns';
import { THEME_DESIGN, type Preferences } from './cardLayouts';
import { dialogPart } from './DialogPart';
import { Icon } from './Icon';

const GroupTitles = dialogPart(() => import('./GroupTitles'), ({ close }) => ({ title: t('cards-titles'), close }));

/** The chosen design's name: the person's own, a preset's, Classic or "Follow the theme". */
export function designName(cards: Preferences): string {
  const own = cards.custom.find((c) => c.id === cards.selected);
  return own ? visible(own.name) : cards.selected === 'classic' ? t('cards-classic')
    : cards.selected === THEME_DESIGN ? t('cards-theme') : t(`cards-preset-${cards.selected}`);
}
export const viewName = (view: ListView, cards: Preferences): string => view === 'design' ? designName(cards) : t(`list-view-${view}`);

/** Bars in place of words: [x, y, width] on a 32 by 22 picture, the first of a card in the accent. */
const BARS: Record<View, readonly (readonly [number, number, number])[]> = {
  line: [[4, 4, 24], [4, 8.5, 24], [4, 13, 24], [4, 17.5, 24]],
  card: [[7, 5, 12], [7, 8, 18], [7, 14, 12], [7, 17, 18]],
  detail: [[7, 5, 12], [7, 8, 18], [7, 11, 18], [7, 14, 9], [7, 17, 14]],
  tiles: [[6, 5, 6], [19, 5, 6], [6, 14, 6], [19, 14, 6]],
  table: [[4, 4, 24], [4, 9, 9], [15, 9, 5], [22, 9, 6], [4, 13, 9], [15, 13, 5], [22, 13, 6], [4, 17, 9], [15, 17, 5], [22, 17, 6]],
};
const CARDS: Record<View, readonly (readonly [number, number, number, number])[]> = { line: [], card: [[4, 2, 24, 8], [4, 11.5, 24, 8]], detail: [[4, 2, 24, 18]],
  tiles: [[4, 2.5, 11, 8], [17, 2.5, 11, 8], [4, 11.5, 11, 8], [17, 11.5, 11, 8]], table: [] };
export const ViewPicture = ({ view }: { view: View }) => <svg className="view-picture" viewBox="0 0 32 22" aria-hidden="true" focusable="false">
  {CARDS[view].map(([x, y, w, h], i) => <rect key={i} data-card x={x} y={y} width={w} height={h} rx="1.5" />)}
  {BARS[view].map(([x, y, w], i) => <rect key={i} data-first={i === 0 || undefined} x={x} y={y} width={w} height="1.5" rx="0.75" />)}
</svg>;

/** A group's head in one look: its name as a bar, on the ground, in the frame or over the line the look gives it. */
const HEAD: Record<TitleLook, CSSProperties> = { classic: { fill: 'none' }, tint: { fill: 'var(--accent)', opacity: 0.3 }, card: { fill: 'none', stroke: 'var(--accent)' }, solid: { fill: 'var(--accent)' }, line: { fill: 'var(--accent)' } };
const TitlePicture = ({ look }: { look: TitleLook }) => <svg className="view-picture" viewBox="0 0 32 22" aria-hidden="true" focusable="false">
  <rect x="4" y={look === 'line' ? 15 : 6} width="24" height={look === 'line' ? 1.5 : 10} rx={look === 'line' ? 0 : 2} style={HEAD[look]} />
  <rect x="7" y="10.25" width="12" height="1.5" rx="0.75" style={look === 'solid' ? { fill: 'var(--surface-1)' } : undefined} />
</svg>;

export function ViewMenu({ view, cards, by, ...source }: PreviewSource & { view: ListView; cards: Preferences; by: GroupBy; designFor?: string; closeDesign: () => void }) {
  const [designs, setDesigns] = useState(false);
  const [colours, setColours] = useState(false);
  const working = useWorkingDetail();
  const look = titleLook(useGroupTitles(), by);
  const place = useRef<HTMLSpanElement>(null);
  const name = viewName(view, cards);
  const items = (): MenuItem[] => [
    ...VIEWS.map((v): MenuItem => ({ label: t(`list-view-${v}`), under: t(`list-view-${v}-hint`), lead: <ViewPicture view={v} />, checked: v === view, run: () => chooseListView(v) })),
    ...(view === 'line' || view === 'card' ? [{ label: t('list-view-working'), under: t('list-view-working-hint'), checked: working, toggle: true, divider: true, run: () => chooseWorkingDetail(!working) } satisfies MenuItem] : []),
    { label: designName(cards), under: t(cards.selected === 'classic' ? 'list-view-classic-hint' : 'list-view-design-hint'), checked: view === 'design', divider: true, run: () => chooseListView('design') },
    { label: t('list-view-designs'), icon: 'idCard', run: () => setDesigns(true) },
    // A table has no groups, so no titles either.
    ...(view === 'table' ? [] : LOOKS.map((l, i): MenuItem => ({ id: `title-${l}`, label: t(LOOK_WORD[l]), title: t('cards-title-named', { name: t(LOOK_WORD[l]) }), lead: <TitlePicture look={l} />, checked: l === look, run: () => chooseShownLook(by, l),
      ...(i === 0 && { divider: true, heading: t('cards-titles') }) }))),
    { label: t('list-view-title-colours'), icon: 'palette', run: () => setColours(true) },
  ];
  return <span ref={place} className="view-menu" data-list-view-menu>
    <Menu label={t('list-view-label', { name })} items={items} align="start" tall className="kit-btn kit-btn--sm view-menu__button">
      <span className="view-menu__word" aria-hidden>{t('list-view-word')}</span><span className="min-w-0 truncate">{name}</span><Icon name="chevronDown" className="size-3.5 flex-none" />
    </Menu>
    <CardThemes {...source} open={designs} onClose={() => { setDesigns(false); place.current?.querySelector('button')?.focus(); }} from={place} />
    {colours && <GroupTitles agents={source.fleet} close={() => { setColours(false); place.current?.querySelector('button')?.focus(); }} />}
  </span>;
}
