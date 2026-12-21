// @vitest-environment jsdom
import { renderToStaticMarkup } from 'react-dom/server';
import { beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import { Focus } from '../screens';

// t-12351 (ADR-0123): the full-size agent page's bar shows the agent's model chip, as its row, pane head and card do: the model and the
// effort as one short line, the provider, model and effort in words as its name; nothing when neither is known.
const agent = (over: Partial<AgentTileModel> = {}): AgentTileModel => ({ id: 'n/a', name: 'claude · amber', accent: '#fff', machine: 'm', workspace: '/w', state: 'idle', preview: '', ...over });
const header = (a: AgentTileModel) => {
  const html = renderToStaticMarkup(<Focus agent={a} onBack={() => {}} />);
  return html.slice(0, html.indexOf('</header>'));
};

beforeEach(() => setLanguage('en'));

describe('the model chip on the full-size agent page', () => {
  it('shows the model and effort, with the provider in its name', () => {
    const head = header(agent({ model: 'opus', effort: 'high', provider: 'anthropic' }));
    expect(head.match(/data-model-chip/g)).toHaveLength(1);
    expect(head).toContain('>opus · high<');
    expect(head).toMatch(/aria-label="[^"]*Anthropic[^"]*opus[^"]*high[^"]*"/);
  });
  it('shows it for a chat agent and a finished one too', () => {
    for (const over of [{ terminal: false }, { closed: true, state: 'finished' as const }]) {
      expect(header(agent({ model: 'sonnet', ...over }))).toContain('>sonnet<');
    }
  });
  it('shows nothing when neither the model nor the effort is known', () => {
    expect(header(agent())).not.toContain('data-model-chip');
  });
});
