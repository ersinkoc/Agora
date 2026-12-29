// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { AgentAvatar } from '../components/kit/AgentAvatar';
import { characterForId, characterForKind } from '../characters/catalog';
import { setAgentLook, setCharacterLookupForTest } from './agentLook';
import { agentChoiceOf, resetAgentLooks, setAgentChoice } from '../net/agentLooks';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
let host: HTMLElement, root: Root;
beforeEach(() => {
  localStorage.clear(); resetAgentLooks(); setAgentLook('logo'); setCharacterLookupForTest(characterForKind, characterForId);
  host = document.createElement('div'); document.body.append(host); root = createRoot(host);
});
afterEach(() => { act(() => root.unmount()); host.remove(); resetAgentLooks(); localStorage.clear(); setAgentLook('logo'); setCharacterLookupForTest(undefined); });

it('distinguishes same-kind agents, follows local changes and leaves the other agent on the general look', () => {
  act(() => root.render(<><AgentAvatar agentId="n/a" kind="codex" accent="var(--agent-mint)" needsYou working role={{ role: 'leader' }} />
    <AgentAvatar agentId="n/b" kind="codex" accent="var(--agent-mint)" /></>));
  act(() => { setAgentChoice('n/a', 'character:watering-can'); });
  const avatars = host.querySelectorAll('.kit-avatar');
  expect(avatars[0]?.querySelector('[data-agent-look=character]')).not.toBeNull();
  expect(avatars[0]?.getAttribute('style')).toContain('--avatar: var(--agent-mint)');
  expect(avatars[0]?.querySelector('[data-leader-crown]')).not.toBeNull();
  expect(avatars[0]?.querySelector('.kit-avatar__dot')).not.toBeNull();
  expect(avatars[1]?.querySelector('[data-agent-look]')).toBeNull();
  act(() => setAgentLook('emoji'));
  expect(avatars[0]?.querySelector('[data-agent-look=character]')).not.toBeNull();
  expect(avatars[1]?.querySelector('[data-agent-look=emoji]')?.textContent).toBe(characterForKind('codex').emoji);
  act(() => { setAgentChoice('n/a', ''); });
  expect(avatars[0]?.querySelector('[data-agent-look=emoji]')?.textContent).toBe(characterForKind('codex').emoji);
});

it('the kind-default choice follows a later kind change and custom choices keep their selected mode', () => {
  setAgentChoice('n/a', 'character:kind');
  const render = (kind: string) => act(() => root.render(<AgentAvatar agentId="n/a" kind={kind} accent="var(--agent-slate)" />));
  render('codex');
  expect(host.querySelector('[data-agent-look=character]')?.getAttribute('style')).toContain(encodeURIComponent('<svg'));
  const visor = host.querySelector('[data-agent-look=character]')?.getAttribute('style');
  render('claude-code');
  expect(host.querySelector('[data-agent-look=character]')?.getAttribute('style')).not.toBe(visor);
  act(() => { setAgentChoice('n/a', 'emoji:pilot'); });
  expect(host.querySelector('[data-agent-look=emoji]')?.textContent).toBe(characterForId('pilot')?.emoji);
  render('codex');
  expect(host.querySelector('[data-agent-look=emoji]')?.textContent).toBe(characterForId('pilot')?.emoji);
});

it('touches a blocked localStorage getter only once when loading, never on cached avatar snapshots', () => {
  const getter = vi.spyOn(window, 'localStorage', 'get').mockImplementation(() => { throw Error('denied'); });
  try {
    resetAgentLooks();
    for (let i = 0; i < 100; i++) expect(agentChoiceOf(`n/${i}`)).toBeUndefined();
    expect(getter).toHaveBeenCalledTimes(1);
  } finally { getter.mockRestore(); }
});
