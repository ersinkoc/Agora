// t-4239 (R3-2): in a pane's tab the agent's name is never cut to a one-letter stub ("s." for "codex · slate" beside "Build server #1").
// There the number gives way instead: the machine before "#N" may shrink, "#N" itself stays whole, and the full id stays its tooltip and
// accessible name. Elsewhere the number is drawn as before.
import { renderToStaticMarkup } from 'react-dom/server';
import { beforeEach, describe, expect, it } from 'vitest';
import { setLanguage, t } from '../i18n';
import { AgentNumber } from './AgentNumber';

beforeEach(() => setLanguage('en'));

describe('an agent number that fits a tab (t-4239)', () => {
  it('lets the machine shrink and keeps "#N" whole', () => {
    const html = renderToStaticMarkup(<AgentNumber fit label={{ text: 'Build server #1', full: 'build/agent-1' }} />);
    expect(html).toMatch(/<span class="[^"]*\btruncate\b[^"]*">Build server<\/span>/);
    expect(html).toMatch(/<span class="[^"]*\bflex-none\b[^"]*"> #1<\/span>/);
    expect(html).toContain('title="build/agent-1"');
    expect(html).toContain(t('agent-number', { id: 'build/agent-1' }));
    expect(html).not.toMatch(/^<span class="[^"]*\bflex-none\b/);
  });

  it('draws a number without a machine, and any number outside a tab, as before', () => {
    expect(renderToStaticMarkup(<AgentNumber fit label={{ text: '#40', full: 'mac/agent-40' }} />)).toContain('<span aria-hidden="true">#40</span>');
    const plain = renderToStaticMarkup(<AgentNumber label={{ text: 'mac #40', full: 'mac/agent-40' }} />);
    expect(plain).toMatch(/^<span class="relative flex-none whitespace-nowrap/);
    expect(plain).toContain('<span aria-hidden="true">mac #40</span>');
  });
});
