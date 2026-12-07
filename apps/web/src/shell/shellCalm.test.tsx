// t-4126: a place with nothing in it says it is calm and what will appear there, at the top of its list, instead of an empty column.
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
const draw = (place: PlaceId, state: PanelState) => {
  const Second = PLACES.find((p) => p.id === place)?.Second;
  if (!Second) throw new Error(`no ${place} place`);
  const props: PlaceProps = { state, sources: {}, actions: {} as HostActions, nav: { place, go: () => {} }, host: { workspace: () => null, panel: () => null, agentList: () => null } };
  return renderToStaticMarkup(<Second {...props} />);
};
const calm = (html: string) => html.match(/<div class="shell-calm" role="status"><p>([^<]*)<\/p><p>([^<]*)<\/p><\/div>/)?.slice(1);

describe.each(['en', 'tr'] as const)('an empty place in %s (t-4126)', (lang) => {
  beforeEach(() => setLanguage(lang));
  it.each([
    ['needs', 'attention-empty', 'shell-calm-needs-hint'],
    ['board', 'board-view-empty-title', 'board-view-empty-hint'],
    ['chat', 'empty-messages-title', 'empty-messages-hint'],
    ['changes', 'empty-changes-title', 'empty-changes-hint'],
  ] as const)('%s says it is calm and what appears there', (place, line, hint) => {
    expect(calm(draw(place, quiet()))).toEqual([t(line), t(hint)]);
    expect(t(hint)).not.toBe(hint);
  });
  it('says nothing once there is something to show', () => {
    expect(draw('board', quiet({ boards: demoBoards }))).not.toContain('shell-calm');
    expect(draw('chat', quiet({ fleet: demoAgents.map((a, i) => ({ ...a, unreadMessages: i === 0 ? 1 : 0 })) }))).not.toContain('shell-calm');
  });
});
