import { describe, expect, it } from 'vitest';
import { pageChat, agentSurface, type SurfaceSigns } from './agentSurface';

const signs = (over: Partial<SurfaceSigns>): SurfaceSigns => ({ terminalSeen: false, chatSession: false, kind: 'claude', running: false, ...over });

describe('agentSurface (t-13780, F519130): an ended agent is never drawn as an empty chat for want of an open terminal', () => {
  it.each([
    // [what, signs, surface]
    ['running, its terminal known', { running: true, terminalSeen: true }, 'terminal'],
    ['running, no terminal (a chat agent, as before)', { running: true }, 'chat'],
    ['running, a terminal kind whose terminal is not known yet: as before', { running: true, kindRuns: 'terminal' }, 'chat'],
    ['ended, its terminal seen on this page', { terminalSeen: true }, 'terminal'],
    ['ended after a reload, a chat adapter session', { chatSession: true }, 'chat'],
    ['ended after a reload, a chat kind on its machine', { kindRuns: 'chat' }, 'chat'],
    ['ended after a reload, a terminal kind on its machine', { kindRuns: 'terminal' }, 'terminal'],
    ['ended after a reload, a Shell', { kind: 'shell' }, 'terminal'],
    ['ended after a reload, an adapter kind (runs as a chat)', { kindRuns: 'adapter' }, 'chat'],
    ['ended, an adapter kind whose terminal was seen', { kindRuns: 'adapter', terminalSeen: true }, 'terminal'],
    ['ended after a reload, its kind not known on this window', {}, 'unknown'],
    // The risky row: a kind that can start both ways. What it did this time wins over its kind's usual way.
    ['ended, a terminal kind that ran with a chat session this time', { kindRuns: 'terminal', chatSession: true }, 'chat'],
    ['ended, a chat kind whose terminal was seen this time', { kindRuns: 'chat', terminalSeen: true }, 'terminal'],
  ] as const)('%s', (_what, over, want) => {
    expect(agentSurface(signs(over as Partial<SurfaceSigns>))).toBe(want);
  });
});

describe('the conversation a page is handed (t-13780, agent-305)', () => {
  it.each([
    ['a chat agent', { terminal: false }, false, 'chat'],
    ['a running terminal agent with a transcript offered', { terminal: true }, true, 'transcript'],
    ['a running terminal agent without one', { terminal: true }, false, undefined],
    ['an ended agent the window cannot tell (no kinds yet)', { terminal: true, closed: true, surfaceUnknown: true, terminalEnded: true }, false, 'chat'],
    ['the same once the kinds arrived and say terminal', { terminal: true, closed: true, terminalEnded: true }, false, 'chat'],
    ['the same once the kinds arrived and say chat', { terminal: false, closed: true }, false, 'chat'],
    ['an ended agent whose terminal this page saw, as before', { terminal: true, closed: true }, false, undefined],
    ['an ended terminal agent with a transcript offered, as before', { terminal: true, closed: true, terminalEnded: true }, true, 'transcript'],
  ] as const)('%s', (_what, a, transcript, want) => {
    expect(pageChat(a, transcript)).toBe(want);
  });
});

describe('a card says how an agent runs only when the window knows it (t-13780)', () => {
  const base = { id: 'n/a', name: 'x · amber', accent: '#fff', machine: 'm', workspace: '/w', state: 'finished' as const, preview: '', closed: true };
  it.each([
    ['a terminal agent', { terminal: true }, 'start-runs-terminal'],
    ['a chat agent', { terminal: false }, 'start-runs-chat'],
    ['an ended agent the window cannot tell', { terminal: true, surfaceUnknown: true as const }, undefined],
  ] as const)('%s', async (_what, over, key) => {
    const { cardValue } = await import('../components/CardFace');
    const { t, setLanguage } = await import('../i18n');
    setLanguage('en');
    expect(cardValue('interface', { agent: { ...base, ...over }, now: 0 })).toBe(key ? t(key) : undefined);
  });
});
