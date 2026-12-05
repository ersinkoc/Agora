// @vitest-environment jsdom
// ADR-0147 Amendment A point 5: an agent's card and pane header say how many Team chat messages wait unread for it, as a neutral chip.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import { demoAgents } from '../fixtures';
import type { AgentTileModel } from '../model';
import { AgentTile } from './AgentTile';
import { UnreadChip, showsUnread } from './UnreadChip';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => {
  setLanguage('en');
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  setLanguage('en');
});

const idle: AgentTileModel = { ...(demoAgents[0] as AgentTileModel), state: 'idle', closed: false, unreadMessages: 3, unreadSinceMs: 1_000 };

describe('the unread chip', () => {
  it('shows the count, with its whole meaning as its name and tooltip, in a neutral chip', () => {
    act(() => root.render(<UnreadChip agent={idle} />));
    const chip = host.querySelector<HTMLElement>('[data-unread]')!;
    expect(chip.textContent).toBe('3 unread');
    expect(chip.getAttribute('aria-label')).toBe('3 Team chat messages it has not read yet');
    expect(chip.dataset.tip).toBe('3 Team chat messages it has not read yet');
    expect(chip.tabIndex).toBe(0);
    // Never the needs-you colour: it waits on the agent, not on the person.
    expect(chip.className).not.toMatch(/needs|attention|warn|amber/);
    act(() => root.render(<UnreadChip agent={{ unreadMessages: 1 }} />));
    expect(host.querySelector('[data-unread]')!.getAttribute('aria-label')).toBe('One Team chat message it has not read yet');
  });

  it('is hidden at 0, when not known, and for an agent that is not running', () => {
    expect(showsUnread({ unreadMessages: 0 })).toBe(false);
    expect(showsUnread({})).toBe(false);
    expect(showsUnread({ unreadMessages: 2, closed: true })).toBe(false);
    act(() => root.render(<><UnreadChip agent={{ unreadMessages: 0 }} /><UnreadChip agent={{ unreadMessages: 4, closed: true }} /></>));
    expect(host.querySelector('[data-unread]')).toBeNull();
  });

  it('sits in the tile without a stop of its own, and the tile says it in its name', () => {
    act(() => root.render(<AgentTile agent={idle} />));
    const tile = host.querySelector<HTMLButtonElement>('button.tile')!;
    const chip = tile.querySelector<HTMLElement>('[data-unread]')!;
    expect(chip.hasAttribute('tabindex')).toBe(false);
    expect(chip.title).toBe('3 Team chat messages it has not read yet');
    expect(tile.getAttribute('aria-label')).toContain('3 unread');
    act(() => root.render(<AgentTile agent={{ ...idle, unreadMessages: 0 }} />));
    expect(host.querySelector('[data-unread]')).toBeNull();
    expect(host.querySelector('button.tile')!.getAttribute('aria-label')).not.toContain('unread');
  });

  it('is said in Turkish', () => {
    setLanguage('tr');
    act(() => root.render(<UnreadChip agent={idle} />));
    const chip = host.querySelector<HTMLElement>('[data-unread]')!;
    expect(chip.textContent).toBe('3 okunmamış');
    expect(chip.getAttribute('aria-label')).toBe('Henüz okumadığı 3 Ekip sohbeti mesajı');
  });
});
