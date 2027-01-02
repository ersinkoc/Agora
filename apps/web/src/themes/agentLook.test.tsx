// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { AgentAvatar } from '../components/kit/AgentAvatar';
import {
  AGENT_LOOK_KEY,
  getAgentLook,
  getCharacterLookup,
  reloadAgentLook,
  setAgentLook,
  setCharacterLoaderForTest,
  setCharacterLookupForTest,
} from './agentLook';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;

const stubLookup = (kind?: string | null) => {
  if (kind === 'codex') return { id: 'visor', emoji: '🤖', svg: 'data:image/svg+xml;charset=utf-8,%3Csvg%3E%3C/svg%3E' };
  return { id: 'spark', emoji: '✨', svg: 'data:image/svg+xml;charset=utf-8,%3Csvg%3E%3C/svg%3E' };
};

beforeEach(() => {
  localStorage.clear();
  setCharacterLookupForTest(undefined);
  setAgentLook('logo');
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
  setCharacterLoaderForTest(undefined);
  setCharacterLookupForTest(undefined);
  setAgentLook('logo');
  localStorage.clear();
});

describe('agentLook', () => {
  it('defaults to logo and ignores malformed stored values', () => {
    expect(getAgentLook()).toBe('logo');
    expect(getCharacterLookup()).toBeUndefined();
    localStorage.setItem(AGENT_LOOK_KEY, 'unknown-mode');
    reloadAgentLook();
    expect(getAgentLook()).toBe('logo');
  });

  it('persists character and emoji locally and clears storage on logo', () => {
    // Keep this storage test from starting a real import that could finish inside the retry test.
    setCharacterLookupForTest(stubLookup);
    setAgentLook('character');
    expect(localStorage.getItem(AGENT_LOOK_KEY)).toBe('character');
    setAgentLook('emoji');
    expect(localStorage.getItem(AGENT_LOOK_KEY)).toBe('emoji');
    setAgentLook('logo');
    expect(localStorage.getItem(AGENT_LOOK_KEY)).toBeNull();
  });

  it('renders character mask, emoji, working class, crown and dot safely on AgentAvatar', () => {
    setCharacterLookupForTest(stubLookup);
    setAgentLook('character');
    act(() => root.render(
      <AgentAvatar accent="var(--agent-teal)" kind="codex" size="m" needsYou working role={{ role: 'leader' }} label="codex" />,
    ));
    expect(host.querySelector('[data-agent-look="character"]')).not.toBeNull();
    expect(host.querySelector('.kit-avatar--working')).not.toBeNull();
    expect(host.querySelector('[data-leader-crown]')).not.toBeNull();
    expect(host.querySelector('.kit-avatar__dot')).not.toBeNull();

    act(() => root.render(
      <AgentAvatar accent="var(--agent-teal)" kind="codex" size="m" working={false} />,
    ));
    expect(host.querySelector('.kit-avatar--working')).toBeNull();

    setAgentLook('emoji');
    act(() => root.render(
      <AgentAvatar accent="var(--agent-teal)" kind="codex" size="m" working />,
    ));
    expect(host.querySelector('[data-agent-look="emoji"]')?.textContent).toBe('🤖');
    expect(host.querySelector('.kit-avatar--working')).toBeNull();
  });

  it('keeps logos when the chunk fails to load and retries on the next choice', async () => {
    let calls = 0;
    setCharacterLoaderForTest(async () => {
      calls += 1;
      if (calls === 1) throw new Error('chunk fetch failed');
      return { characterForKind: stubLookup };
    });

    await act(async () => {
      setAgentLook('character');
      await Promise.resolve();
      await Promise.resolve();
    });
    expect(calls).toBe(1);
    expect(getCharacterLookup()).toBeUndefined();
    act(() => root.render(<AgentAvatar accent="var(--agent-teal)" kind="codex" size="m" />));
    expect(host.querySelector('[data-agent-look="character"]')).toBeNull();

    await act(async () => {
      setAgentLook('emoji');
      await vi.waitFor(() => {
        expect(calls).toBe(2);
        expect(getCharacterLookup()).toBe(stubLookup);
      }, { timeout: 1000 });
    });
    act(() => root.render(<AgentAvatar accent="var(--agent-teal)" kind="codex" size="m" />));
    expect(host.querySelector('[data-agent-look="emoji"]')?.textContent).toBe('🤖');
  });
});
