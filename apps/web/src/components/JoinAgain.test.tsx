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
    // t-19180: how long, only where it is known.
    const now = Date.UTC(2027, 0, 1);
    expect(offlineWord({ lastSeenMs: now - 2 * 86_400_000 }, now)).toMatch(/^(offline · 2 days|çevrimdışı · 2 gün)$/);
    expect(offlineWord({ lastSeenMs: 0 }, now)).toBe(t('shell-machine-offline'));
    expect(offlineWord({ ...lapsed, lastSeenMs: now - 1000 }, now)).toBe(t('shell-machine-join-again'));
  });
});

describe.each(['en', 'tr'] as const)('a machine whose certificate is about to end (t-6766) in %s', (lang) => {
  const ending = { id: 'laptop-2', name: 'Laptop', certEndingMs: ENDED };
  const before = ENDED - 5 * 86_400_000;
  it('the owner gets a calm notice with the date and the same two commands', () => {
    setLanguage(lang);
    const date = new Intl.DateTimeFormat(lang, { dateStyle: 'medium' }).format(ENDED);
    const out = renderToStaticMarkup(<JoinAgain m={ending} owner now={before} />);
    expect(out).toContain(html(t('machine-cert-ending', { date })));
    expect(out).toContain(html(t('machine-cert-ending-why')));
    expect(out).not.toContain('kit-tone-needs');
    expect(out).not.toContain(html(t('machine-join-again')));
    expect(out).toContain('agora hub code');
    expect(out).toContain('--id laptop-2');
  });

  it('a member only reads that the owner can; an end that has passed, or no clock, says nothing', () => {
    setLanguage(lang);
    expect(renderToStaticMarkup(<JoinAgain m={ending} owner={false} now={before} />)).toContain(html(t('machine-join-again-member')));
    expect(renderToStaticMarkup(<JoinAgain m={ending} owner now={ENDED} />)).toBe('');
    expect(renderToStaticMarkup(<JoinAgain m={ending} owner />)).toBe('');
  });

  it('an ended certificate still shows the needs-to-join-again card, never the notice', () => {
    setLanguage(lang);
    const out = renderToStaticMarkup(<JoinAgain m={{ ...lapsed, certEndingMs: ENDED + 1 }} owner now={ENDED - 1} />);
    expect(out).toContain(html(t('machine-join-again')));
    expect(out).toContain('kit-tone-needs');
  });
});
