// Empty states that belong to a place's list, and lists whose main area already says what is empty.
import { beforeEach, describe, expect, it } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import { setLanguage, t } from '../i18n';
import { demoAgents, demoBoards, demoMachines } from '../fixtures';
import type { PanelState } from '../layout/panels';
import type { HostActions } from '../layout/builtinPanels';
import type { MachineModel } from '../net/view';
import { PLACES } from './places';
import type { PlaceId, PlaceProps } from './place';

const quiet = (over: Partial<PanelState> = {}): PanelState => ({
  fleet: demoAgents.map((a) => ({ ...a, unreadMessages: 0 })), machines: demoMachines as MachineModel[], approvals: [], attention: [], changed: [],
  messages: [], boards: [], projects: [], now: 0, link: 'live', ...over,
});
const draw = (place: PlaceId, state: PanelState, area: 'Second' | 'Main' = 'Second') => {
  const Area = PLACES.find((p) => p.id === place)?.[area];
  if (!Area) throw new Error(`no ${area} area in ${place}`);
  const props: PlaceProps = { state, sources: {}, actions: {} as HostActions, nav: { place, go: () => {} }, host: { workspace: () => null, panel: () => null, agentList: () => null } };
  return renderToStaticMarkup(<Area {...props} />);
};
const calm = (html: string) => html.match(/<div class="shell-calm" role="status"><p>([^<]*)<\/p><p>([^<]*)<\/p><\/div>/)?.slice(1);

describe.each(['en', 'tr'] as const)('an empty place in %s (t-4126)', (lang) => {
  beforeEach(() => setLanguage(lang));
  it.each([
    ['board', 'board-view-empty-title', 'board-view-empty-hint'],
    ['changes', 'empty-changes-title', 'empty-changes-hint'],
  ] as const)('%s says it is calm and what appears there', (place, line, hint) => {
    expect(calm(draw(place, quiet()))).toEqual([t(line), t(hint)]);
    expect(t(hint)).not.toBe(hint);
  });
  it.each([
    ['needs', 'attention-empty', 'shell-calm-needs-hint'],
    ['chat', 'empty-messages-title', 'empty-messages-hint'],
  ] as const)('%s keeps the empty state in the main area', (place, title, hint) => {
    expect(draw(place, quiet())).not.toContain(t(title));
    const main = draw(place, quiet(), 'Main');
    expect(main).toContain(t(title));
    expect(main).toContain(t(hint));
  });
  it('says nothing once there is something to show', () => {
    expect(draw('board', quiet({ boards: demoBoards }))).not.toContain('shell-calm');
    expect(draw('chat', quiet({ fleet: demoAgents.map((a, i) => ({ ...a, unreadMessages: i === 0 ? 1 : 0 })) }))).not.toContain('shell-calm');
  });
});

// t-5434 (UI round 9): Home's second area has no Projects heading with nothing under it (the first run), as Board's list.
describe('Home\'s second area (t-5434)', () => {
  beforeEach(() => setLanguage('en'));
  const heading = (html: string) => html.includes(`<div class="shell-group"><span>${t('shell-projects')}</span>`);
  it('shows the Projects heading only when there is a project', () => {
    expect(heading(draw('home', quiet({ fleet: [] })))).toBe(false);
    expect(heading(draw('home', quiet()))).toBe(true);
  });
});
