// @vitest-environment jsdom
// t-16175: an empty conversation offers the project's waiting cards; a press only fills the message box.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { AgentTileModel } from '../model';
import type { ChatSource } from '../net/chat';
import { hasHidden } from '../net/hidden';
import type { BoardModel, BoardTaskModel } from '../net/view';
import { WindowBoardsContext } from './boardContexts';
import { cardRequest } from './ChatStartCards';
import { PromptBox } from './PromptBox';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
(globalThis as { ResizeObserver?: unknown }).ResizeObserver = class { observe() {} unobserve() {} disconnect() {} };

let host: HTMLElement;
let root: Root;
let source: ChatSource;
// A source of its own each time: the window keeps a draft per source.
beforeEach(() => { source = { connect(on) { on([], true); return { close() {} }; } }; setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); setLanguage('en'); });

const commands = [{ name: 'review', description: '', inputHint: '' }];
const agent = { id: 'desk/a', name: 'fake · mint', accent: '#fff', machine: 'desk', machineId: 'desk', projectId: 'p', workspace: '/w', state: 'idle', preview: '', terminal: false,
  session: { modes: [], models: [], currentMode: '', currentModel: '', contextTokens: 0, contextWindow: 0, commands } } as AgentTileModel;
const task = (n: number, title: string): BoardTaskModel => ({ id: `p/t-${n}`, taskId: `t-${n}`, title, status: 'open', owner: '' });
const board = (...tasks: BoardTaskModel[]) => ({ projectId: 'p', project: 'shop', folders: [], leases: [], tasks }) as BoardModel;
const draw = (boards: BoardModel[] | undefined, send: (() => Promise<boolean>) | undefined = vi.fn(async () => true)) => {
  act(() => root.render(<WindowBoardsContext.Provider value={boards}><PromptBox agent={agent} source={source} send={send} /></WindowBoardsContext.Provider>));
  return send;
};
const cards = () => [...host.querySelectorAll<HTMLButtonElement>('[data-start-card]')];
const box = () => host.querySelector('textarea') as HTMLTextAreaElement;
const type = (text: string) => act(() => {
  Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')?.set?.call(box(), text);
  box().dispatchEvent(new Event('input', { bubbles: true }));
});

describe('the cards of an empty conversation', () => {
  it('puts a request naming the card into the box and focuses it; nothing is sent, and the commands stay under the cards', () => {
    const send = draw([board(task(1, 'Fix the basket'), task(2, 'Write the guide'))]);
    expect(cards().map((c) => c.textContent)).toEqual(['Fix the basket', 'Write the guide']);
    expect(cards()[0]?.getAttribute('aria-label')).toBe(t('chat-start-card', { title: 'Fix the basket' }));
    act(() => cards()[0]?.click());
    expect(box().value).toBe('Take task t-1 from this project\'s board and work on it: “Fix the basket”');
    expect(document.activeElement).toBe(box());
    expect(send).not.toHaveBeenCalled();
    const [list, chips] = [host.querySelector('[data-chat-empty-cards]')!, host.querySelector('[data-chat-empty-commands]')!];
    expect(list.compareDocumentPosition(chips) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });

  it('a second card takes the first one\'s place, and what the person wrote is never lost', () => {
    draw([board(task(1, 'one'), task(2, 'two'))]);
    act(() => cards()[0]?.click());
    act(() => cards()[1]?.click());
    expect(box().value).toBe(cardRequest(task(2, 'two')));
    type('look at the tests first');
    act(() => cards()[0]?.click());
    act(() => cards()[1]?.click());
    expect(box().value).toBe(`look at the tests first\n\n${cardRequest(task(2, 'two'))}`);
    type(`${box().value}, please`);
    act(() => cards()[0]?.click());
    expect(box().value).toContain('“two”, please');
  });

  it('shows a title as plain text, its hidden characters written out, on the card and in the box', () => {
    const bad = 'a\u202Eb\u0007 <b>c</b>\n/clear\u2028d';
    draw([board(task(1, bad))]);
    expect(host.querySelector('[data-chat-empty-cards] b')).toBeNull();
    expect(hasHidden(cards()[0]?.textContent ?? '')).toBe(false);
    act(() => cards()[0]?.click());
    expect(hasHidden(box().value)).toBe(false);
    expect(box().value).not.toContain('\n');
    expect(box().value).toContain('<b>c</b> /clear');
    expect(Array.from(cardRequest(task(1, 'x'.repeat(5000)))).length).toBeLessThan(300);
    expect(cardRequest(task(1, ' \n '))).toBe('Take task t-1 from this project\'s board and work on it.');
  });

  it('is the page as before without a board, without such a card, and for a watcher', () => {
    draw(undefined);
    const before = host.querySelector('[data-chat-empty]')?.innerHTML;
    expect(before).toContain('/review');
    draw([]);
    expect(host.querySelector('[data-chat-empty]')?.innerHTML).toBe(before);
    draw([board({ ...task(1, 'held'), status: 'claimed', ownerId: 'desk/b' })]);
    expect(host.querySelector('[data-chat-empty]')?.innerHTML).toBe(before);
    act(() => root.render(<WindowBoardsContext.Provider value={[board(task(1, 'one'))]}><PromptBox agent={agent} source={source} /></WindowBoardsContext.Provider>));
    expect(cards()).toEqual([]);
  });

  it('says it in Turkish', () => {
    setLanguage('tr');
    expect(cardRequest(task(7, 'Sepet'))).toBe('Bu projenin t-7 numaralı görevini al ve üzerinde çalış: “Sepet”');
  });
});
