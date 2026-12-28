// @vitest-environment jsdom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import { ApprovalBanner } from './ApprovalBanner';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

function conversation() {
  setLanguage('en');
  const pane = document.createElement('div');
  pane.dataset.chatPane = '';
  document.body.append(pane);
  const root = createRoot(pane);
  const answer = vi.fn();
  const draw = (...ids: string[]) => act(() => root.render(<>
    {ids.map(id => <ApprovalBanner key={id} pinned onResolve={answer} approval={{
      id, node: 'n', localId: id, agentId: 'n/a', agentName: 'a', machineName: 'm', action: 'run_command', detail: 'git status', expiresAtMs: 0,
    }} />)}
    <form><textarea /></form>
  </>));
  draw('one', 'two');
  const button = (label: string) => [...pane.querySelectorAll('button')].find(b => b.textContent === label)!;
  return { pane, draw, button, answer, field: pane.querySelector('textarea')!, close: () => act(() => root.unmount()) };
}

afterEach(() => document.body.replaceChildren());

it.each(['Deny', 'Allow'])('after %s focus the next request itself, then the composer', async label => {
  const chat = conversation();
  try {
    chat.button(label).focus();
    await chat.draw('two');
    const card = chat.pane.querySelector('[data-pinned-request="two"]')!;
    expect(document.activeElement).toBe(card);
    card.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
    expect(chat.answer).not.toHaveBeenCalled();
    chat.button(label).focus();
    await chat.draw();
    expect(document.activeElement).toBe(chat.field);
  } finally { chat.close(); }
});

it('leaves focus with the writer or a control picked during the update', async () => {
  const chat = conversation();
  try {
    chat.field.focus();
    await chat.draw('two');
    expect(document.activeElement).toBe(chat.field);
    chat.button('Deny').focus();
    chat.draw();
    const other = document.createElement('button');
    document.body.append(other);
    other.focus();
    await Promise.resolve();
    expect(document.activeElement).toBe(other);
  } finally { chat.close(); }
});
