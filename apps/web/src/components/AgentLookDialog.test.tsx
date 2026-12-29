// @vitest-environment jsdom
import { act, useState } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import AgentLookDialog from './AgentLookDialog';
import { AgentLookDialogHost, askAgentLook } from './AgentLookChoice';
import { forgetSession } from '../net/sessionMemory';
import type { AgentTileModel } from '../model';
import { AGENT_LOOKS_KEY, MAX_AGENT_LOOK_BYTES, agentChoiceOf, agentLooksSnapshot, resetAgentLooks, setAgentChoice } from '../net/agentLooks';
import { characterForId, characterForKind } from '../characters/catalog';
import { getAgentLook, setAgentLook, setCharacterLookupForTest } from '../themes/agentLook';
import { t } from '../i18n';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
const target = { id: 'n/a', name: 'codex · mint', kind: 'codex', accent: 'var(--agent-mint)' };
let host: HTMLElement, root: Root;
function Example() {
  const [open, setOpen] = useState(false);
  return <><button id="opener" onClick={() => setOpen(true)}>Choose</button>{open && <AgentLookDialog target={target} close={() => setOpen(false)} />}</>;
}
const button = (text: string) => [...document.querySelectorAll<HTMLButtonElement>('[role=dialog] button')].find(el => el.textContent === text)!;
const click = (el: HTMLElement) => act(() => el.click());
async function open() {
  await act(async () => root.render(<Example />));
  const opener = host.querySelector<HTMLButtonElement>('#opener')!;
  await act(async () => { opener.focus(); opener.click(); });
}
const submit = () => act(() => document.querySelector('form')!.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true })));
function cardFocus(waiting: boolean, inSheet: boolean) {
  const fixture = document.createElement('div'); document.body.append(fixture);
  const more = (needsYou: boolean) => {
    const row = document.createElement('div'); if (needsYou) row.dataset.needsYou = '';
    const button = document.createElement('button'); button.dataset.agentMore = target.id;
    button.textContent = needsYou ? 'Waiting More' : 'List More'; row.append(button); fixture.append(row); return button;
  };
  const waitingMore = more(true), listMore = more(false);
  const panel = document.createElement('div'); panel.dataset.agentBack = target.id;
  panel.id = `agent-back-${waiting ? 'waiting' : 'all'}-${target.id}`;
  const action = document.createElement('button'); action.textContent = 'Choose character'; panel.append(action);
  const layer = inSheet ? document.createElement('div') : panel;
  if (inSheet) { layer.dataset.agentSheet = target.id; layer.tabIndex = -1; layer.append(panel); }
  fixture.append(layer);
  return { fixture, layer, action, expected: waiting ? waitingMore : listMore };
}
async function askFromCard() {
  const agent: AgentTileModel = { ...target, machine: 'Laptop', machineId: 'n', workspace: 'proj', state: 'idle', preview: '' };
  await act(async () => root.render(<AgentLookDialogHost agents={[agent]} />));
  return agent;
}
beforeEach(() => {
  localStorage.clear(); resetAgentLooks(); setAgentLook('logo'); setCharacterLookupForTest(characterForKind, characterForId);
  host = document.createElement('main'); document.body.append(host); root = createRoot(host);
});
afterEach(async () => {
  await act(async () => root.unmount()); host.remove(); localStorage.clear(); resetAgentLooks(); setAgentLook('logo'); setCharacterLookupForTest(undefined);
});

describe('personal appearance draft', () => {
  it.each(['body', 'sheet'] as const)('returns to the same agent’s waiting More after a Safari tap leaves focus on %s', async focus => {
    const card = cardFocus(true, true);
    try {
      const agent = await askFromCard();
      if (focus === 'sheet') card.layer.focus(); else document.body.focus();
      expect(document.activeElement).toBe(focus === 'sheet' ? card.layer : document.body);
      await act(async () => { askAgentLook(agent); card.layer.remove(); });
      await vi.waitFor(() => expect(document.querySelector('[data-agent-choice-dialog]')).not.toBeNull());
      await act(async () => button(t('layout-cancel')).click());
      await vi.waitFor(() => expect(document.activeElement).toBe(card.expected));
    } finally { card.fixture.remove(); }
  });

  it('finds the recreated list More after a desktop card-back action, rather than the duplicate waiting More', async () => {
    const card = cardFocus(false, false);
    card.expected.remove();
    try {
      const agent = await askFromCard(); card.action.focus();
      await act(async () => { askAgentLook(agent); card.layer.remove(); });
      await vi.waitFor(() => expect(document.querySelector('[data-agent-choice-dialog]')).not.toBeNull());
      const replacement = document.createElement('button'); replacement.dataset.agentMore = target.id;
      replacement.textContent = 'Recreated List More'; card.fixture.append(replacement);
      await act(async () => button(t('layout-cancel')).click());
      await vi.waitFor(() => expect(document.activeElement).toBe(replacement));
    } finally { card.fixture.remove(); }
  });

  it('keeps the desktop row opener even when a back for the same agent is present', async () => {
    const card = cardFocus(true, true), row = document.createElement('button');
    row.dataset.agentRow = target.id; row.textContent = 'Agent row'; card.fixture.append(row);
    try {
      const agent = await askFromCard(); row.focus();
      await act(async () => { askAgentLook(agent); card.layer.remove(); });
      await vi.waitFor(() => expect(document.querySelector('[data-agent-choice-dialog]')).not.toBeNull());
      await act(async () => button(t('layout-cancel')).click());
      await vi.waitFor(() => expect(document.activeElement).toBe(row));
    } finally { card.fixture.remove(); }
  });

  it('forgets an open chooser when the session ends and keeps this browser’s saved preference', async () => {
    const agent: AgentTileModel = { ...target, machine: 'Laptop', machineId: 'n', workspace: 'proj', state: 'idle', preview: '' };
    setAgentChoice(target.id, 'character:visor');
    await act(async () => { root.render(<AgentLookDialogHost agents={[agent]} />); askAgentLook(agent); });
    await vi.waitFor(() => expect(document.querySelector('[data-agent-choice-dialog]')).not.toBeNull());
    act(() => forgetSession('start'));
    expect(document.querySelector('[data-agent-choice-dialog]')).not.toBeNull();
    await act(async () => forgetSession('end'));
    expect(document.querySelector('[data-agent-choice-dialog]')).toBeNull();
    expect(agentChoiceOf(target.id)).toBe('character:visor');
  });

  it('does not replace General look when the already-active Character mode is clicked', async () => {
    await open(); click(button(t('look-choice-character'))); submit();
    expect(agentChoiceOf(target.id)).toBeUndefined();
    expect(localStorage.getItem(AGENT_LOOKS_KEY)).toBeNull();
  });
  it('previews without writing, Cancel discards, and focus returns to its opener', async () => {
    await open();
    expect(document.querySelector('[data-agent-choice-keys]')).toBeNull();
    click(button(t('look-choice-watering-can')));
    expect(localStorage.getItem(AGENT_LOOKS_KEY)).toBeNull();
    expect(document.querySelector('.agent-choice-preview [data-agent-look=character]')).not.toBeNull();
    await act(async () => button(t('layout-cancel')).click());
    expect(agentChoiceOf(target.id)).toBeUndefined();
    await vi.waitFor(() => expect(document.activeElement?.id).toBe('opener'));
  });

  it('saves one choice, reopens it, and clears both its mode and character with General look', async () => {
    await open(); click(button(t('look-choice-watering-can'))); submit();
    expect(agentChoiceOf(target.id)).toBe('character:watering-can');
    expect(getAgentLook()).toBe('logo');
    await act(async () => host.querySelector<HTMLButtonElement>('#opener')!.click());
    expect(button(t('look-choice-watering-can')).getAttribute('aria-checked')).toBe('true');
    click(button(t('look-choice-general'))); submit();
    expect(agentChoiceOf(target.id)).toBeUndefined();
    expect(agentLooksSnapshot().get(target.id)?.id).toBe('');
    expect(getAgentLook()).toBe('logo');
  });

  it('keeps Character and Emoji drafts when switching mode and saves only the chosen mode', async () => {
    await open(); click(button(t('look-choice-toolbox')));
    click(button(t('look-choice-emoji')));
    const emoji = document.querySelector<HTMLButtonElement>('[data-agent-choice-emojis] button:nth-child(2)')!;
    click(emoji);
    click(button(t('look-choice-character')));
    expect(button(t('look-choice-toolbox')).getAttribute('aria-checked')).toBe('true');
    click(button(t('look-choice-emoji')));
    expect(document.querySelector('[data-agent-choice-emojis] button:nth-child(2)')?.getAttribute('aria-checked')).toBe('true');
    submit();
    expect(agentChoiceOf(target.id)).toBe('emoji:pilot');
  });

  it('arrow keys select only the draft; keyboard help appears after key use and Escape cancels', async () => {
    await open();
    const own = button(t('look-choice-own'));
    await act(async () => { own.focus(); own.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true, cancelable: true })); });
    expect(button(t('look-choice-visor')).getAttribute('aria-checked')).toBe('true');
    expect(document.querySelector('[data-agent-choice-keys]')).not.toBeNull();
    expect(agentChoiceOf(target.id)).toBeUndefined();
    await act(async () => document.activeElement?.dispatchEvent(new KeyboardEvent('keydown', { key: 'End', bubbles: true, cancelable: true })));
    expect(button(t('look-choice-lantern')).getAttribute('aria-checked')).toBe('true');
    await act(async () => document.activeElement?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true })));
    expect(document.querySelector('[role=dialog]')).toBeNull();
    expect(agentChoiceOf(target.id)).toBeUndefined();
  });

  it('saves a new character, reopens it after other drafts and keeps the existing agent choice separate', async () => {
    setAgentChoice('n/other', 'character:boomerang');
    await open(); click(button(t('look-choice-balloon'))); submit();
    expect(agentChoiceOf(target.id)).toBe('character:balloon');
    expect(agentChoiceOf('n/other')).toBe('character:boomerang');
    await act(async () => host.querySelector<HTMLButtonElement>('#opener')!.click());
    expect(button(t('look-choice-balloon')).getAttribute('aria-checked')).toBe('true');
    click(button(t('look-choice-lantern')));
    await act(async () => button(t('layout-cancel')).click());
    expect(agentChoiceOf(target.id)).toBe('character:balloon');
    await act(async () => host.querySelector<HTMLButtonElement>('#opener')!.click());
    expect(button(t('look-choice-balloon')).getAttribute('aria-checked')).toBe('true');
  });

  it('brings the saved last character into view on open and when returning from Emoji', async () => {
    const original = Object.getOwnPropertyDescriptor(HTMLElement.prototype, 'scrollIntoView');
    const scroll = vi.fn();
    Object.defineProperty(HTMLElement.prototype, 'scrollIntoView', { configurable: true, value: scroll });
    try {
      setAgentChoice(target.id, 'character:lantern');
      await open();
      expect(scroll.mock.contexts).toContain(button(t('look-choice-lantern')));
      scroll.mockClear();
      click(button(t('look-choice-emoji'))); click(button(t('look-choice-character')));
      expect(scroll.mock.contexts).toContain(button(t('look-choice-lantern')));
    } finally {
      if (original) Object.defineProperty(HTMLElement.prototype, 'scrollIntoView', original);
      else Reflect.deleteProperty(HTMLElement.prototype, 'scrollIntoView');
    }
  });

  it('does not overwrite choices saved by a newer window', async () => {
    const raw = JSON.stringify({ v: 2, looks: {} }); localStorage.setItem(AGENT_LOOKS_KEY, raw); resetAgentLooks();
    await open();
    expect(button(t('layout-save')).disabled).toBe(true);
    expect(document.querySelector('[role=alert]')?.textContent).toBe(t('look-choice-newer'));
    click(button(t('layout-cancel')));
    expect(localStorage.getItem(AGENT_LOOKS_KEY)).toBe(raw);
  });

  it('leaves an unknown future choice intact until the person explicitly changes it', async () => {
    const raw = JSON.stringify({ v: 1, looks: { [target.id]: { id: 'character:future-drawing', at: 100 } } });
    localStorage.setItem(AGENT_LOOKS_KEY, raw); resetAgentLooks();
    await open(); submit();
    expect(localStorage.getItem(AGENT_LOOKS_KEY)).toBe(raw);
    await act(async () => host.querySelector<HTMLButtonElement>('#opener')!.click());
    click(button(t('look-choice-general'))); submit();
    expect(agentLooksSnapshot().get(target.id)?.id).toBe('');
  });

  it('refreshes protection on a v2 storage event and restores an editable v1 without discarding the draft', async () => {
    await open(); click(button(t('look-choice-watering-can')));
    const future = JSON.stringify({ v: 2, looks: {} });
    await act(async () => { localStorage.setItem(AGENT_LOOKS_KEY, future); window.dispatchEvent(new StorageEvent('storage', { key: AGENT_LOOKS_KEY, newValue: future })); });
    expect(button(t('layout-save')).disabled).toBe(true);
    expect(document.querySelector('[role=alert]')?.textContent).toBe(t('look-choice-newer'));
    const editable = JSON.stringify({ v: 1, looks: {} });
    await act(async () => { localStorage.setItem(AGENT_LOOKS_KEY, editable); window.dispatchEvent(new StorageEvent('storage', { key: AGENT_LOOKS_KEY, oldValue: future, newValue: editable })); });
    expect(button(t('layout-save')).disabled).toBe(false);
    expect(document.querySelector('[role=alert]')).toBeNull();
    expect(button(t('look-choice-watering-can')).getAttribute('aria-checked')).toBe('true');
    submit();
    expect(agentChoiceOf(target.id)).toBe('character:watering-can');
  });

  it('shows a rejected size-limit write and preserves the previous cache', async () => {
    const prefix = { v: 1, looks: {}, extra: '' };
    const raw = JSON.stringify({ ...prefix, extra: 'x'.repeat(MAX_AGENT_LOOK_BYTES - JSON.stringify(prefix).length - 4) });
    localStorage.setItem(AGENT_LOOKS_KEY, raw); resetAgentLooks();
    await open(); click(button(t('look-choice-watering-can'))); submit();
    expect(document.querySelector('[role=dialog]')).not.toBeNull();
    expect(document.querySelector('[role=alert]')?.textContent).toBe(t('look-choice-too-large'));
    expect(localStorage.getItem(AGENT_LOOKS_KEY)).toBe(raw);
    expect(agentChoiceOf(target.id)).toBeUndefined();
  });
});
