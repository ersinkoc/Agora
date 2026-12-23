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

  // t-13635 row 4: the line above a section is true for every control in it: each section says its own, and a section that keeps one
  // thing elsewhere says that too.
  it('says each section\'s own scope, true for every control in it', () => {
    const owner = host({ reach: { hub: true, agents: true, shared: true, audit: true } });
    const line = (section: string) => {
      const html = renderToStaticMarkup(<Main {...props(section, owner)} />);
      return (/data-applies-to[^>]*>([\s\S]*?)<\/p>/.exec(html)?.[1] ?? '').replace(/<[^>]+>/g, '');
    };
    expect(line('advanced')).toContain('this window on this device');
    expect(line('helpers')).toContain('your account');
    expect(line('sign-in')).toContain('your account');
    expect(line('sign-in')).toContain(t('shell-settings-scope-wider-idle'));
    expect(line('appearance')).toContain(t('shell-settings-scope-wider-themes'));
    expect(line('plugins')).toContain('your Agora');
    expect(line('plugins')).toContain(t('shell-settings-scope-wider-plugins'));
    for (const lang of ['en', 'tr'] as const) {
      setLanguage(lang);
      for (const key of ['shell-settings-scope-wider-idle', 'shell-settings-scope-wider-themes', 'shell-settings-scope-wider-plugins']) expect(t(key), `${lang} ${key}`).not.toBe(key);
    }
  });

  it('names the scope before the section and limits activity to the owner', () => {
    const owner = host({ reach: { hub: true, agents: true, shared: true, audit: true } });
    for (const [section, scope] of [['appearance', 'this window on this device'], ['devices', 'your account'], ['audit', 'your Agora']] as const) {
      const html = renderToStaticMarkup(<Main {...props(section, owner)} />);
      expect(html).toContain(`<b>${scope}</b>`);
      expect(html.indexOf('data-applies-to')).toBeLessThan(html.indexOf('data-drawn'));
    }
    expect(renderToStaticMarkup(<Main {...props('audit', host())} />)).toContain('data-drawn="appearance"');
  });

  it('names the open section only once above its settings', () => {
    const html = renderToStaticMarkup(<Main {...props('terminal', host())} />);
    expect(html).toContain('<h2 class="shell-main__title">Terminal</h2>');
    expect(html).not.toContain('class="set-card__h">Terminal</h3>');
  });

  it('lists the sections a window offers, the chosen one current, and marks a waiting device', () => {
    const html = renderToStaticMarkup(<Second {...props('passkeys', host({ waiting: 2 }))} />);
    expect(html.match(/class="kit-row"/g)).toHaveLength(12);
    expect(html).toMatch(/aria-current="true"[^>]*>(<[^>]+>)*Sign-in and lock/);
    expect(html).toContain('2 waiting');
    const alone = renderToStaticMarkup(<Second {...props(undefined)} />);
    expect(alone).not.toContain('Sign-in and lock');
    expect(alone).not.toContain('waiting');
    expect(html).toContain('data-settings-flows-link');
    expect(alone).not.toContain('data-settings-flows-link');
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
    expect(crumb('helper')).toEqual(['Your Agora', 'Helpers']);
    const first = SETTINGS_SECTIONS.find((s) => s.id === firstSection(host().reach));
    expect(first).toBeDefined();
    expect(crumb(undefined)).toEqual(['This window', t(first?.labelKey ?? '')]);
    expect(crumb('machines')).toEqual(crumb(undefined));
  });
});
