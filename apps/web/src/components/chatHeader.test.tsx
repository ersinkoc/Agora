// @vitest-environment jsdom
// t-11614 slice 2 (docs/ux/agent-chat.md M5, M6): the chat bar draws the usage button only where its frame has none of its own (a pane's
// meta row has one), and a frame with no chat bar (the phone) still has History, opened from the agent's ⋯ menu through historyAsk.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import { historyAsk } from '../net/historyAsk';
import { PromptBox } from './PromptBox';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); historyAsk.done(); });

const agent: AgentTileModel = { id: 'n/a', name: 'a', accent: '#fff', machine: 'm', workspace: '/w', state: 'idle', preview: '', terminal: false };
const header = () => host.querySelector('[data-chat-header]');
const button = (name: string) => header()?.querySelector(`button[aria-label="${name}"]`) ?? null;

describe('the chat bar above a conversation', () => {
  it('draws the usage button by default (the full page), and History beside it', () => {
    act(() => root.render(<PromptBox agent={agent} send={async () => true} />));
    expect(button('Plan limits')).not.toBeNull();
    expect(button('History')).not.toBeNull();
  });

  it('leaves the usage button to a frame that draws its own (a pane), and keeps History', () => {
    act(() => root.render(<PromptBox agent={agent} usage={false} send={async () => true} />));
    expect(button('Plan limits')).toBeNull();
    expect(button('History')).not.toBeNull();
  });

  it('without the bar, opens History when the agent\'s menu asks for it, and only for that agent', () => {
    act(() => root.render(<PromptBox agent={agent} bar={false} send={async () => true} />));
    expect(header()).toBeNull();
    expect(host.querySelector('button[aria-label="History"]')).toBeNull();
    act(() => historyAsk.ask('n/other'));
    expect(document.querySelector('[role=dialog]')).toBeNull();
    act(() => historyAsk.ask('n/a'));
    expect(document.querySelector('[role=dialog]')?.textContent).toContain('History');
    // The ask is answered: closing and drawing again does not reopen it.
    expect(historyAsk.get()).toBeUndefined();
  });
});
