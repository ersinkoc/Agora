// @vitest-environment jsdom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import type { MessageModel } from '../net/view';
import type { OfficePlace } from './directory';
import { Traffic } from './Traffic';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

// Office round 5: a message's Visit buttons say Sender and Recipient, short enough for one row, and name whom they visit to a reader.
describe('Traffic\'s message actions', () => {
  it('label Sender and Recipient with the names they visit, and visit them', () => {
    setLanguage('en');
    const place = (id: string, name: string): [string, OfficePlace] =>
      [id, { location: { machine: 'laptop', floor: 'proj', agent: id }, kind: 'agent', name, machine: 'laptop' }];
    const message: MessageModel = { from: 'acp-chat · mint', to: 'acp-chat · amber', fromId: 'n/a1', toId: 'n/a2', body: 'hi', atMs: 1, crossMachine: false };
    const visits: (string | undefined)[] = [];
    const host = document.createElement('div');
    const root = createRoot(host);
    act(() => root.render(<Traffic messages={[message]} agents={new Map([place('n/a1', 'acp-chat · mint'), place('n/a2', 'acp-chat · amber')])}
      routes={new Map()} onVisit={(location) => visits.push(location.agent)} onRoute={() => {}} />));
    const buttons = [...host.querySelectorAll<HTMLButtonElement>('.office-message-actions button')];
    expect(buttons.map((button) => [button.textContent, button.getAttribute('aria-label')])).toEqual([
      ['Sender', 'Visit the sender, acp-chat · mint'], ['Recipient', 'Visit the recipient, acp-chat · amber'],
    ]);
    act(() => buttons.forEach((button) => button.click()));
    expect(visits).toEqual(['n/a1', 'n/a2']);
    act(() => root.unmount());
  });
});
