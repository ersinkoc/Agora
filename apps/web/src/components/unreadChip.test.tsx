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

it('shows a wake alongside its reason and keeps the tile compact in either language', () => {
  const agent = { ...idle, unreadWakeOutcome: 2 as const, unreadWakeReason: 4 };
  act(() => root.render(<UnreadChip agent={agent} />));
  expect(host.textContent).toBe('3 unread · accepted, waiting (Busy)');
  expect(host.querySelector('[data-unread]')?.getAttribute('aria-label')).toContain('someone is typing. A wake-up was accepted. Its turn has not started yet');
  setLanguage('tr');
  act(() => root.render(<UnreadChip agent={agent} nested />));
  expect(host.textContent).toBe('3 okunmamış');
  expect(host.querySelector('[data-unread]')?.getAttribute('title')).toContain('Tur henüz başlamadı');
  act(() => root.render(<UnreadChip agent={{ ...idle, unreadWakeOutcome: 1 }} />));
  expect(host.querySelector('[data-unread]')?.getAttribute('data-tip')).toContain('bir tur başlattı');
});

it('says the short wake word on the chip and keeps the long sentence as its title', () => {
  // ADR-0190 Amendment B: "started" / "accepted, waiting (reason)"; the reason alone reads as before.
  act(() => root.render(<UnreadChip agent={{ ...idle, unreadWakeOutcome: 1 }} />));
  expect(host.textContent).toBe('3 unread · started');
  expect(host.querySelector('[data-unread]')?.getAttribute('data-tip')).toContain('A wake-up started a turn');
  act(() => root.render(<UnreadChip agent={{ ...idle, unreadWakeOutcome: 2 }} />));
  expect(host.textContent).toBe('3 unread · accepted, waiting');
  act(() => root.render(<UnreadChip agent={{ ...idle, unreadWakeReason: 4 }} />));
  expect(host.textContent).toBe('3 unread · Busy');
  setLanguage('tr');
  act(() => root.render(<UnreadChip agent={{ ...idle, unreadWakeOutcome: 1 }} />));
  expect(host.textContent).toBe('3 okunmamış · başladı');
  act(() => root.render(<UnreadChip agent={{ ...idle, unreadWakeOutcome: 2, unreadWakeReason: 4 }} />));
  expect(host.textContent).toBe('3 okunmamış · kabul edildi, bekliyor (Meşgul)');
  // A nested tile stays the count only; the sentence is its title.
  act(() => root.render(<UnreadChip agent={{ ...idle, unreadWakeOutcome: 1 }} nested />));
  expect(host.textContent).toBe('3 okunmamış');
});

it('explains why messages wait without losing the open action or widening a nested tile', () => {
  const agent = { ...idle, unreadWakeReason: 1 };
  act(() => root.render(<UnreadChip agent={agent} onOpen={() => {}} />));
  const button = host.querySelector('button')!;
  expect(button.textContent).toContain('No leader');
  expect(button.getAttribute('aria-label')).toContain('Choose one from the agent menu');
  expect(button.dataset.tip).toContain('Team chat');
  act(() => root.render(<UnreadChip agent={agent} nested />));
  expect(host.textContent).toBe('3 unread');
  expect(host.querySelector('[data-unread]')?.getAttribute('title')).toContain('No leader');
});

it('says that text stands in the agent’s input box, or that its terminal is too narrow, and what to do', () => {
  const says = (reason: number) => {
    act(() => root.render(<UnreadChip agent={{ ...idle, unreadWakeReason: reason }} />));
    return [host.textContent, host.querySelector('[data-unread]')!.getAttribute('aria-label')];
  };
  expect(says(6)).toEqual(['3 unread · Text in its input box', '3 Team chat messages it has not read yet. Text stands in its input box, so Agora cannot tell it. Send or clear that text in its terminal']);
  expect(says(7)).toEqual(['3 unread · Terminal too narrow', '3 Team chat messages it has not read yet. Its terminal is too narrow for Agora to tell it. Make it at least 40 columns wide']);
  setLanguage('tr');
  expect(says(6)[0]).toBe('3 okunmamış · Giriş kutusunda yazı var');
  expect(says(7)[0]).toBe('3 okunmamış · Terminali çok dar');
});
