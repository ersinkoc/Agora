import { beforeEach, describe, expect, it } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import { setLanguage } from '../i18n';
import { demoAgents, demoMachines } from '../fixtures';
import type { PanelState } from '../layout/panels';
import type { HostActions } from '../layout/builtinPanels';
import type { MachineModel } from '../net/view';
import type { AgentTileModel } from '../model';
import { PLACES } from './places';
import type { PlaceProps } from './place';

// t-4422 (round 4 close audit item 8): Changes and Machines start their main area with a head, a title and one fact line, as Home,
// Usage and Team chat do.
beforeEach(() => setLanguage('en'));

const changed = demoAgents.filter((a) => (a.filesChanged ?? 0) > 0) as AgentTileModel[];
const state = (over: Partial<PanelState> = {}): PanelState => ({
  fleet: demoAgents, machines: demoMachines as MachineModel[], approvals: [], attention: [], changed, messages: [], boards: [], projects: [],
  now: 0, link: 'live', ...over,
});
const draw = (place: 'changes' | 'machines', item?: string, over: Partial<PanelState> = {}) => {
  const Main = PLACES.find((p) => p.id === place)?.Main;
  if (!Main) throw new Error(place);
  const props: PlaceProps = {
    state: state(over), sources: {}, actions: { openAgent: () => {} } as unknown as HostActions, nav: { place, item, go: () => {} },
    host: { workspace: () => null, panel: () => null, agentList: () => null },
  };
  return renderToStaticMarkup(<Main {...props} />);
};
const head = (html: string) => html.match(/<header class="shell-main-head"><h2 class="shell-main__title">([^<]*)<\/h2>(?:<span class="shell-meta">([^<]*)<\/span>)?(?:<span class="shell-main-head__action">.*?<\/span>)?<\/header>/)?.slice(1, 3);
const addButton = /<button[^>]*aria-expanded="(true|false)"[^>]*>(?:(?!<\/button>).)*Add a machine<\/button>/;

describe('a place head', () => {
  it('heads Changes with how many agents changed how many files, for all projects or the chosen one', () => {
    const files = changed.reduce((n, a) => n + (a.filesChanged ?? 0), 0);
    expect(changed.length).toBeGreaterThan(1);
    expect(head(draw('changes'))).toEqual(['Changes', `${changed.length} agents · ${files} files`]);
    const one = changed.filter((a) => a.projectId === 'demo-login');
    expect(head(draw('changes', 'demo-login'))).toEqual(['login-fix', `${one.length} agents · ${one.reduce((n, a) => n + (a.filesChanged ?? 0), 0)} files`]);
    // Nothing changed: the title alone, over the empty state.
    expect(head(draw('changes', undefined, { changed: [] }))).toEqual(['Changes', undefined]);
  });

  it('heads Machines with how many are online, and a chosen machine with its own state', () => {
    const online = demoMachines.filter((m) => m.online).length;
    expect(head(draw('machines'))).toEqual(['Machines', `${online} of ${demoMachines.length} online`]);
    expect(head(draw('machines', 'winpc'))?.[0]).toBe('Windows PC');
    expect(head(draw('machines', 'winpc'))?.[1]).toBe('offline');
    expect(head(draw('machines', 'laptop'))?.[1]).toMatch(/^\d+ agents?$/);
  });

  // t-5295 (t-5281's newcomer walk): once agents exist, Home has no "Add a machine"; the Machines head has it, with Home's words, and it
  // unfolds Home's join steps. Never for a guest or a viewer.
  it('offers "Add a machine" on the Machines head, folded until asked, and the join steps when the window for new machines is open', () => {
    const html = draw('machines');
    expect(html.match(addButton)?.[1]).toBe('false');
    expect(html).toMatch(/<div id="[^"]+" hidden="" class="shell-machines-add"><\/div>/);
    const open = (over: Partial<PanelState> = {}) => {
      const Main = PLACES.find((p) => p.id === 'machines')?.Main;
      if (!Main) throw new Error('machines');
      const pairing = { window: { open: true, closesAtMs: 600_000, pending: 0 }, cards: [], recent: [], offline: false, onAnswer: async () => ({}), onOpen: async () => true, onClose: async () => true };
      const props: PlaceProps = {
        state: state(over), sources: {}, actions: { openAgent: () => {}, pairing } as unknown as HostActions, nav: { place: 'machines', go: () => {} },
        host: { workspace: () => null, panel: () => null, agentList: () => null },
      };
      return renderToStaticMarkup(<Main {...props} />);
    };
    const opened = open();
    expect(opened.match(addButton)?.[1]).toBe('true');
    expect(opened).toContain('agora hub code');
    // A chosen machine's head is its own: no action there.
    expect(draw('machines', 'laptop')).not.toMatch(addButton);
    // No machine yet: the empty state carries it.
    expect(draw('machines', undefined, { machines: [] })).toMatch(addButton);
  });

  it('never offers it to a guest or a viewer', () => {
    expect(draw('machines', undefined, { guest: true })).not.toMatch(addButton);
    expect(draw('machines', undefined, { watching: true })).not.toMatch(addButton);
    expect(draw('machines', undefined, { guest: true, machines: [] })).not.toMatch(addButton);
  });

  it('says it in Turkish too', () => {
    setLanguage('tr');
    expect(head(draw('machines'))?.[1]).toMatch(/çevrimiçi/);
    expect(head(draw('changes'))?.[1]).toMatch(/dosya/);
  });
});
