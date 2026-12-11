import { describe, expect, it } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import { setLanguage, t } from '../i18n';
import { JoinAgain, offlineWord } from './JoinAgain';

const ENDED = Date.UTC(2026, 11, 1);
const lapsed = { id: 'laptop-2', name: 'Laptop', certEndedMs: ENDED };
// The words as static HTML spells them (Turkish has apostrophes).
const html = (text: string) => text.replaceAll("'", '&#x27;');

describe.each(['en', 'tr'] as const)('a machine that needs to join again (t-6183) in %s', (lang) => {
  it('the owner reads why and gets the two commands, the second with the machine\'s own id', () => {
    setLanguage(lang);
    const out = renderToStaticMarkup(<JoinAgain m={lapsed} owner />);
    expect(out).toContain(html(t('machine-join-again')));
    expect(out).toContain('kit-tone-needs');
    expect(out).toContain('agora hub code');
    expect(out).toContain('--id laptop-2');
    expect(out).toContain(html(t('machine-join-again-kept')));
    expect(out).not.toContain(html(t('machine-join-again-member')));
    expect(out).toContain(html(t('machine-join-again-step-code')));
    expect(renderToStaticMarkup(<JoinAgain m={lapsed} owner hub="Build server" />)).toContain(html(t('machine-join-again-step-code-on', { hub: 'Build server' })));
  });

  it('anyone else reads that the owner can, in the neutral tone, with no command', () => {
    setLanguage(lang);
    const out = renderToStaticMarkup(<JoinAgain m={lapsed} owner={false} />);
    expect(out).toContain(html(t('machine-join-again-member')));
    expect(out).not.toContain('kit-tone-needs');
    expect(out).not.toContain('agora');
  });

  it('says nothing for a machine that does not, and the list word follows', () => {
    setLanguage(lang);
    expect(renderToStaticMarkup(<JoinAgain m={{ ...lapsed, certEndedMs: undefined }} owner />)).toBe('');
    expect(offlineWord(lapsed)).toBe(t('shell-machine-join-again'));
    expect(offlineWord({})).toBe(t('shell-machine-offline'));
  });
});
