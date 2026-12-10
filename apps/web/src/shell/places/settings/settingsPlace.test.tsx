import { beforeEach, describe, expect, it } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import { setLanguage, t } from '../../../i18n';
import type { PanelState } from '../../../layout/panels';
import type { HostActions } from '../../../layout/builtinPanels';
import type { PlaceProps, SettingsHost } from '../../place';
import { settingsPlace } from './index';
import { SETTINGS_GROUPS, SETTINGS_SECTIONS, firstSection } from './sections';

beforeEach(() => setLanguage('en'));

const state: PanelState = { fleet: [], machines: [], approvals: [], attention: [], changed: [], messages: [], boards: [], projects: [], now: 0, link: 'live' };
const props = (item: string | undefined, settings?: SettingsHost): PlaceProps => ({
  state, sources: {} as PlaceProps['sources'], actions: {} as HostActions,
  nav: { place: 'settings', item, go: () => {} },
  host: { workspace: () => null, panel: () => null, agentList: () => null, settings },
});
const host = (over: Partial<SettingsHost> = {}): SettingsHost => ({
  reach: { hub: true, agents: true, shared: true }, waiting: 0, draw: (s) => <p data-drawn={s} />, ...over,
});
const Second = settingsPlace.Second!;
const Main = settingsPlace.Main;

describe('the Settings place', () => {
  it('names every section and group in English and Turkish', () => {
    for (const lang of ['en', 'tr'] as const) {
      setLanguage(lang);
      for (const s of SETTINGS_SECTIONS) expect(t(s.labelKey), `${lang} ${s.labelKey}`).not.toBe(s.labelKey);
      for (const g of SETTINGS_GROUPS) if (g.labelKey) expect(t(g.labelKey), `${lang} ${g.labelKey}`).not.toBe(g.labelKey);
    }
  });

  it('lists the sections a window offers, the chosen one current, and marks a waiting device', () => {
    const html = renderToStaticMarkup(<Second {...props('passkeys', host({ waiting: 2 }))} />);
    expect(html.match(/class="kit-row"/g)).toHaveLength(12);
    expect(html).toMatch(/aria-current="true"[^>]*>(<[^>]+>)*Sign-in and lock/);
    expect(html).toContain('2 waiting');
    const alone = renderToStaticMarkup(<Second {...props(undefined)} />);
    expect(alone).not.toContain('Sign-in and lock');
    expect(alone).not.toContain('waiting');
  });

  it('draws Terminal and Advanced itself, the rest through the window, and falls back when a section is not offered', () => {
    expect(renderToStaticMarkup(<Main {...props('terminal', host())} />)).toContain('Lines of history');
    const advanced = renderToStaticMarkup(<Main {...props('advanced', host())} />);
    expect(advanced).toContain('Sharper block and line drawing');
    // Your packs: an empty block (hidden by settings.css) while this browser keeps none.
    expect(advanced).toContain('<div class="set-card__block shell-settings__packs"></div>');
    expect(renderToStaticMarkup(<Main {...props('plugins', host())} />)).toContain('Manage plugins…');
    expect(renderToStaticMarkup(<Main {...props('sessions', host())} />)).toContain('data-drawn="sign-in"');
    expect(renderToStaticMarkup(<Main {...props('sign-in', host({ reach: { hub: false, agents: false, shared: false } }))} />)).toContain('data-drawn="appearance"');
  });

  it('preserves the section and marks selectable rows with the register ID', () => {
    const markup = renderToStaticMarkup(<Main {...props('terminal/terminal-history', host())} />);
    expect(markup).toContain('data-settings-section="terminal"');
    expect(markup).toContain('data-setting-row="terminal-history"');
  });

  it('leads to the Settings page while the window offers no drawing', () => {
    expect(renderToStaticMarkup(<Main {...props('keyboard')} />)).toContain('href="#/device/keyboard"');
  });

  it('names the section the main area shows in the breadcrumb, old anchors included, and the first when none was chosen (t-4268)', () => {
    const crumb = (item: string | undefined) => settingsPlace.trail?.(props(item, host())).map((c) => c.label);
    expect(crumb('helper')).toEqual(['Helpers']);
    const first = SETTINGS_SECTIONS.find((s) => s.id === firstSection(host().reach));
    expect(first).toBeDefined();
    expect(crumb(undefined)).toEqual([t(first?.labelKey ?? '')]);
    expect(crumb('machines')).toEqual(crumb(undefined));
  });
});
