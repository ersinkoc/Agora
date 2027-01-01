import { readFileSync, readdirSync } from 'node:fs';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { shortCount } from './components/sessionChoice';
import { actionKey } from './pages/auditWords';
import { addWords, chooseLanguage, directionOf, getLanguage, getLanguagePreference, pickLanguage, setLanguage, subscribeLanguage, t } from './i18n';

// Every key the UI asks for must exist in locales/en/web.ftl (a missing key would render as its id).
function sources(dir: string): string[] {
  return readdirSync(dir, { withFileTypes: true }).flatMap((e) =>
    e.isDirectory() ? (e.name === 'gen' ? [] : sources(`${dir}/${e.name}`)) : /\.tsx?$/.test(e.name) && !/\.test\./.test(e.name) ? [`${dir}/${e.name}`] : []);
}

describe('i18n', () => {
  // Node exposes the system locale through navigator too; translation assertions must choose their own language.
  beforeEach(() => setLanguage('en'));
  it('uses the selected language for compact counts and singular or plural labels', () => {
    for (const language of ['en', 'tr']) {
      setLanguage(language);
      const trCount = language === 'tr';
      expect(shortCount(48_200)).toBe(trCount ? '48,2 bin' : '48.2K');
      expect(shortCount(1_200_000)).toBe(trCount ? '1,2 milyon' : '1.2M');
      for (const count of [0, 1, 2]) {
        const tr = language === 'tr';
        const characters = tr ? 'karakter' : count === 1 ? 'character' : 'characters';
        expect(t('prompt-length', { count })).toBe(`${count} ${characters}`);
        expect(t('terminal-copy-offer-length', { count })).toBe(`(${count} ${characters})`);
        expect(t('agent-tokens', { count })).toBe(tr ? `${count} token kullanıldı` : `${count} ${count === 1 ? 'token' : 'tokens'} used`);
      }
    }
  });

  it('uses each independent count for English plurals', () => {
    expect(t('flow-sign-limits-line', { tasks: 2, steps: 1, checks: 1 })).toBe('2 tasks · 1 step a task · 1 check an hour');
    expect(t('flow-run-ended-back', { count: 1 })).toContain('Went back once');
    expect(t('map-label', { machines: 1, agents: 2 })).toBe('A map of 1 machine and 2 agents');
    expect(t('shell-usage-project-line', { count: 2, total: 1, tokens: '1' })).toBe('2 agents · 1 token');
    expect(t('board-filter-count', { count: 0, total: 1 })).toBe('0 of 1 task');
  });

  it('has every literal key used with t()', () => {
    const keys = new Set<string>();
    for (const f of sources('src')) {
      for (const m of readFileSync(f, 'utf8').matchAll(/\bt\('([a-z0-9-]+)'/g)) keys.add(m[1] as string);
    }
    expect(keys.size).toBeGreaterThan(5);
    for (const k of keys) expect(t(k, { tool: 't', task: 't', machine: 'm', id: 'i', name: 'n', count: 1, former: 'no', accepted: 1, outcome: 1, online: 1, total: 1, when: 'w', code: 1, reason: 'r', amount: '$1', date: 'd', kind: 'k', agentKind: 'a', node: 'n', percent: 1, used: 'u', size: 's', stderr_tail: 't', detail: 'd', details: 'd', page: 'p', rpc_code: 'r', stage: 's', minutes: 5, days: 2, hours: 3, kinds: 'k', min: 8, fingerprint: 'f', machines: 'm', max: 1, field: 'f', token: 't', base: 'b', label: 'l', labels: 'l', fg: 'f', bg: 'b', ratio: 1, scheme: 's', program: 'p', value: 'v', settings: 's', where: 'w', file: 'f', address: 'a', os: 'o', what: 'w', state: 's', time: 't', day: 'd', short: 's', done: 1, title: 't', agent: 'a', project: 'p', colour: 'c', control: 'c', text: 't', region: 'r', values: 'v', from: 'f', to: 't', version: 'v', author: 'a', licence: 'l', key: 'k', command: 'c', n: 1, format: 'f', list: 'l', space: 's', keys: 'k', part: 'p', mine: 'm', theirs: 't', a: 'a', b: 'b', panels: 'p', panel: 'p', names: 'n', port: 1, agents: 1, mount: 'm', free: 'f', parent: 'p', browser: 'b', system: 's', branch: 'b', publisher: 'p', lines: 2, role: 'r', old: 'o', usual: 'u', window: 'w', ago: 'a', route: 'r', path: 'p', group: 'g', leader: 'l', holder: 'h', commits: 2, missing: 'm', paths: 'p', reach: 'r', left: 'l', length: 'n', target: 't', warn: 1, tokens: 't', doing: 1, added: 1, removed: 1, limit: 1, then: 't', who: 'w', column: 'c', note: 'n', step: 's', bound: 1, after: 'a', dir: 'd', device: 'd', tasks: 1, flow: 'f', steps: 's', checks: 1, choice: 'c', sha: 'abcd1234', kept: 'k', hub: 'h', age: 'a', seconds: 1, repository: 'r', given: 1, own: 1, sentence: 's', named: 'no', host: 'h', header: 'h' }), k).not.toBe(k);
  });
  it('has no message id twice in a locale file (the second would silently win or lose)', () => {
    for (const lang of readdirSync('../../locales')) {
      for (const file of readdirSync(`../../locales/${lang}`).filter((f) => f.endsWith('.ftl'))) {
        const ids = [...readFileSync(`../../locales/${lang}/${file}`, 'utf8').matchAll(/^([a-z][a-z0-9_-]*) =/gm)].map((m) => m[1] as string);
        const twice = ids.filter((id, i) => ids.indexOf(id) !== i);
        expect(twice, `${lang}/${file}`).toEqual([]);
      }
    }
  });
  it('has the dynamic state and theme keys', () => {
    for (const s of ['working', 'needs-you', 'finished', 'idle', 'unknown']) expect(t(`state-${s}`)).not.toBe(`state-${s}`);
    for (const s of ['dark', 'light']) expect(t(`theme-${s}`)).not.toBe(`theme-${s}`);
  });
  it('has the audit trail\'s reasons and outcomes', () => {
    for (const k of ['owner-only', 'signed-out', 'failed']) expect(t(`audit-${k}`)).not.toBe(`audit-${k}`);
    for (const k of ['done', 'sent', 'allowed-once', 'allowed-always', 'denied']) expect(t(`audit-outcome-${k}`)).not.toBe(`audit-outcome-${k}`);
    for (const a of ['sign_in', 'session_end', 'user.add', 'user.code', 'AgentStop', 'ApprovalResolve', 'node.resynced', 'plugin_catalog.on', 'plugin_catalog.off', 'plugin_catalog.key', 'plugin_catalog.update', 'plugin_catalog.install', 'plugin_catalog.upgrade']) expect(t(actionKey(a)), a).not.toBe(actionKey(a));
    for (const kind of ['run', 'edit', 'read', 'fetch', 'delete', 'start', 'skip', 'other']) {
      const key = actionKey(`approval.decision.${kind}`);
      expect(t(key), key).not.toBe(key);
    }
  });
  it('lays the page out right to left for the languages written that way', () => {
    for (const l of ['ar', 'he', 'fa-IR', 'ur']) expect(directionOf(l), l).toBe('rtl');
    for (const l of ['en', 'tr', 'de', '']) expect(directionOf(l), l).toBe('ltr');
  });
  it('pluralizes', () => {
    expect(t('machines-online', { count: 1 })).toBe('1 machine online');
    expect(t('machines-online', { count: 2 })).toBe('2 machines online');
  });
  it('speaks Turkish when asked and falls back to English per message', () => {
    expect(pickLanguage('tr-TR')).toBe('tr');
    expect(pickLanguage('de')).toBe('en');
    expect(pickLanguage(undefined)).toBe('en');
    setLanguage('tr');
    expect(t('state-needs-you')).toBe('Sizi bekliyor');
    expect(t('machines-online', { count: 2 })).toBe('2 makine çevrimiçi');
    setLanguage('en');
    expect(t('state-needs-you')).toBe('Needs you');
  });
  it('keeps a card\'s own words apart: the same keys in both languages, none also in web.ftl (t-15510)', () => {
    const ids = (src: string) => [...src.matchAll(/^([a-z0-9-]+) =/gm)].map((m) => m[1] as string);
    const web = new Set(ids(readFileSync('../../locales/en/web.ftl', 'utf8')));
    for (const file of ['reach-proxy.ftl', 'device.ftl', 'office.ftl', 'audit.ftl', 'card-design.ftl', 'flow-setup.ftl']) {
      const en = ids(readFileSync(`../../locales/en/${file}`, 'utf8'));
      const tr = ids(readFileSync(`../../locales/tr/${file}`, 'utf8'));
      expect(en.length, file).toBeGreaterThan(5);
      expect([...en].sort(), file).toEqual([...tr].sort());
      expect(en.filter((k) => web.has(k)), file).toEqual([]);
    }
  });
  it('adds a card\'s words once, and finds a key asked for before they came (t-15510)', () => {
    expect(t('i18n-test-late-word')).toBe('i18n-test-late-word');
    addWords('en', 'i18n-test-late-word = Came later');
    addWords('en', 'i18n-test-late-word = Came later');
    expect(t('i18n-test-late-word')).toBe('Came later');
    setLanguage('tr');
    expect(t('reach-proxy-ack')).toBe('Anlıyorum');
    setLanguage('en');
    expect(t('reach-proxy-ack')).toBe('I understand');
  });
  it('has a later part\'s words in the person\'s language as soon as its code is there, never English first (t-15541)', () => {
    setLanguage('tr');
    expect([t('office-title'), t('keys-title')]).toEqual(['Ofis', 'Klavye']);
    setLanguage('en');
    expect([t('office-title'), t('keys-title')]).toEqual(['Office', 'Keyboard']);
  });
  it('has a Turkish message for every English one', () => {
    const ids = (src: string) => [...src.matchAll(/^([a-z0-9-]+) =/gm)].map((m) => m[1]);
    const en = ids(readFileSync('../../locales/en/web.ftl', 'utf8'));
    const tr = new Set(ids(readFileSync('../../locales/tr/web.ftl', 'utf8')));
    expect(en.filter((k) => !tr.has(k as string))).toEqual([]);
  });
});

describe('browser language preference', () => {
  afterEach(() => {
    chooseLanguage('system');
    setLanguage('en');
    vi.unstubAllGlobals();
  });

  it('uses an explicit choice until the user returns to the browser language', () => {
    const saved = new Map<string, string>();
    vi.stubGlobal('navigator', { language: 'tr-TR' });
    vi.stubGlobal('localStorage', {
      setItem: (key: string, value: string) => saved.set(key, value),
      removeItem: (key: string) => saved.delete(key),
    });
    expect(chooseLanguage('en')).toBe(true);
    expect(getLanguage()).toBe('en');
    expect(getLanguagePreference()).toBe('en');
    expect(saved.get('ui.language')).toBe('en');
    expect(chooseLanguage('system')).toBe(true);
    expect(saved.has('ui.language')).toBe(false);
    expect(getLanguagePreference()).toBe('system');
    expect(getLanguage()).toBe('tr');
  });

  it('updates the current page even when persistence is refused', () => {
    vi.stubGlobal('localStorage', {
      setItem: () => { throw new Error('storage refused'); },
      removeItem: () => { throw new Error('storage refused'); },
    });
    const documentElement = { lang: '', dir: '' };
    vi.stubGlobal('document', { documentElement });
    const listener = vi.fn();
    const unsubscribe = subscribeLanguage(listener);
    expect(chooseLanguage('tr')).toBe(false);
    expect(t('language-label')).toBe('Dil');
    expect(documentElement).toEqual({ lang: 'tr', dir: 'ltr' });
    expect(listener).toHaveBeenCalledOnce();
    unsubscribe();
    chooseLanguage('en');
    expect(listener).toHaveBeenCalledOnce();
  });
});
