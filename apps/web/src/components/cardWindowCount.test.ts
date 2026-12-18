// t-10753 polish survey: a card's context line wrote its figures raw ("42000 / 100000") beside "58,000 tokens left". Both figures are
// now written as the window's language writes numbers, as the remaining count is.
import { afterEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import { cardValue } from './CardFace';

const agent = (contextTokens: number, contextWindow: number): AgentTileModel => ({
  id: 'm/agent-1', kind: 'codex', machineId: 'm', projectId: 'p', state: 'working', name: 'Nova',
  accent: 'var(--agent-sky)', machine: 'm', workspace: '/src', preview: '',
  session: { currentMode: '', currentModel: '', contextTokens, contextWindow, modes: [], models: [], config: [], commands: [] },
} as unknown as AgentTileModel);

describe('a card\'s context figures', () => {
  afterEach(() => setLanguage('en'));

  it('are written as the window\'s language writes numbers, beside the remaining count', () => {
    setLanguage('en');
    expect(cardValue('window', { agent: agent(42000, 100000), now: 1 })).toBe('42,000 / 100,000');
    expect(cardValue('remaining', { agent: agent(42000, 100000), now: 1 })).toBe('58,000 tokens left');
    setLanguage('tr');
    expect(cardValue('window', { agent: agent(42000, 100000), now: 1 })).toBe('42.000 / 100.000');
  });

  it('are left out when the agent names no context window', () => {
    setLanguage('en');
    expect(cardValue('window', { agent: agent(42000, 0), now: 1 })).toBeUndefined();
  });
});
