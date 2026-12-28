// @vitest-environment jsdom
import { act, type ReactNode } from 'react';
import { createRoot } from 'react-dom/client';
import { renderToStaticMarkup } from 'react-dom/server';
import { beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import type { ChatLine } from '../net/chat';
import type { BoardModel, BoardTaskModel, MessageModel } from '../net/view';
import { homeReviewItem } from '../net/homeQueue';
import { homeItemLabel } from '../shell/HomeQueue';
import { Item, UserText, ToolSteps } from './ChatEntry';
import { transcript } from '../net/transcript';
import { BoardColumns } from './BoardBody';
import { plainProse } from './boardColumns';
import { parseMailboxMessage } from './chatMailboxParse';
import { TaskRefText } from './TaskRef';
import { BoardEditContext } from './boardContexts';
import type { BoardEditApi } from '../net/boardEdit';
import { FlowContext } from '../flows/flowSource';
import { demoFlowRuns, fixedFlowSource } from '../flows/flowDemo';
import { FlowPage } from '../flows/FlowPage';
import { StopFlowDialog } from '../flows/FlowBoard';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
beforeEach(() => setLanguage('en'));

// F518951: "⚠️" in an answer, a message or a task's title read `⚠\u{fe0f}`; the rule that keeps an emoji whole stood only in a task's
// details. Each place is read twice: the emoji stays, and every other hidden character of the same text still shows as its code (the text
// comes from agents): a selector after a letter, a joiner between letters or after a last emoji, a direction override, a tag character.
const EMOJI = '\u26a0\ufe0f 1\ufe0f\u20e3 \u{1f469}\u200d\u{1f467}';
const BAD = 'x\ufe0f a\u200db \u{1f469}\u200d. \u202ez \u{e0041}';
const TEXT = `${EMOJI} ${BAD}`;
const SHOWN = `${EMOJI} x\\u{fe0f} a\\u{200d}b \u{1f469}\\u{200d}. \\u{202e}z \\u{e0041}`;

const words = (html: string) => { const d = document.createElement('div'); d.innerHTML = html; return d; };
const drawn = (node: ReactNode) => {
  const host = document.createElement('div');
  const root = createRoot(host);
  act(() => root.render(node));
  const said = host.textContent ?? '';
  act(() => root.unmount());
  return said;
};
const line = (text: string, extra: Partial<ChatLine> = {}): ChatLine => ({ id: 1, atMs: 1, role: 'agent', kind: 'text', text, path: '', ...extra });
const task = (extra: Partial<BoardTaskModel> = {}): BoardTaskModel => ({ id: 'p:t-1', taskId: 't-1', title: TEXT, status: 'open', owner: '', ...extra });
const board = (tasks: BoardTaskModel[]): BoardModel => ({ projectId: 'p', project: 'shop', folders: [], leases: [], tasks });

describe('an emoji is whole and any other hidden character shows as its code', () => {
  it('in text with task numbers (answers, messages, a task\'s history)', () => { expect(drawn(<TaskRefText text={TEXT} />)).toBe(SHOWN); });
  it('in an answer, its bold words and its link', () => {
    const draw = (text: string) => words(renderToStaticMarkup(<>{transcript([line(text)]).map((i) => <Item key={i.id} item={i} notice={() => null} />)}</>)).textContent;
    expect(draw(TEXT)).toContain(SHOWN);
    expect(draw(`**${TEXT}**`)).toContain(SHOWN);
    expect(draw(`[${TEXT}](https://example.com/)`)).toContain(SHOWN);
  });
  it('but not in an answer\'s code, which shows every one', () => {
    const html = words(renderToStaticMarkup(<>{transcript([line('`ok \u2714\ufe0f`')]).map((i) => <Item key={i.id} item={i} notice={() => null} />)}</>));
    expect(html.textContent).toContain('ok \u2714\\u{fe0f}');
  });
  it('in what the person wrote', () => { expect(words(renderToStaticMarkup(<UserText line={line(TEXT)} />)).textContent).toContain(SHOWN); });
  it('in an agent\'s thought', () => { expect(drawn(<ToolSteps lines={[]} thoughts={[{ id: 'h1', text: TEXT, atMs: 0, endMs: 0, before: 0 }]} running />)).toContain(SHOWN); });
  it('in a Team chat message, as it is drawn and as it is searched', () => {
    const p = parseMailboxMessage({ id: 'm-1', from: 'a', to: '#project', body: TEXT, atMs: 1 } as unknown as MessageModel);
    expect(JSON.stringify(p)).toContain(JSON.stringify(SHOWN).slice(1, -1));
    expect(JSON.stringify(p)).not.toContain('\u202e');
    // Code is copied and run: there every hidden character shows, as in an answer's code.
    const code = parseMailboxMessage({ id: 'm-2', from: 'a', to: '#project', body: 'Title\nlook \u2714\ufe0f `a \u2714\ufe0f`\n```\nb \u2714\ufe0f\n```', atMs: 1 } as unknown as MessageModel);
    expect(JSON.stringify(code.blocks)).toContain('look \u2714\ufe0f ');
    for (const c of ['a', 'b']) expect(JSON.stringify(code.blocks)).toContain(`"${c} \u2714\\\\u{fe0f}"`);
  });
  it('on a board card: its title, its parent\'s title and why it was given back', () => {
    const html = words(renderToStaticMarkup(<BoardColumns board={board([task({ parent: { id: 'p:t-9', title: TEXT }, fields: { releaseReason: TEXT } } as Partial<BoardTaskModel>)])} />));
    const said = (html.textContent ?? '').replace(/[\u2068\u2069]/g, '');
    expect(said.split(SHOWN).length - 1).toBe(3);
    expect(html.innerHTML).not.toContain('\u202e');
  });
  it('in the words read aloud while a card is dragged', () => {
    expect(plainProse(TEXT, 200)).toBe(SHOWN);
    expect(plainProse('ab\u{1f469}\u200d\u{1f467}cd', 5)).toBe('ab\u{1f469}…');
  });
  it('in the name of a task that waits for review, on Home', () => {
    const s = { boards: [board([task({ status: 'review', review: { state: 'waiting' } } as unknown as Partial<BoardTaskModel>)])], approvals: [] } as unknown as Parameters<typeof homeItemLabel>[0];
    expect(homeItemLabel(s, homeReviewItem('p:t-1'))).toBe(SHOWN);
  });
  it('in a task\'s details: its own title and the one it waits for', async () => {
    const tasks = [task(), task({ id: 'p:t-2', taskId: 't-2' })];
    const read = async (_p: string, id: string) => (id === 't-1' ? { detail: '', dependsOn: ['t-2'] } : { detail: '' });
    const host = document.body.appendChild(document.createElement('div'));
    const root = createRoot(host);
    act(() => root.render(<BoardEditContext.Provider value={{ read } as unknown as BoardEditApi}><BoardColumns board={board(tasks)} /></BoardEditContext.Provider>));
    act(() => [...host.querySelectorAll('button')].find((b) => b.getAttribute('aria-label')?.startsWith('Details for'))?.click());
    await act(async () => { await Promise.resolve(); await Promise.resolve(); });
    const dialog = document.querySelector('[data-board-task-dialog]');
    expect(dialog?.textContent?.split(SHOWN).length).toBe(3);
    expect(dialog?.querySelector('[data-task-dependency="t-2"]')?.getAttribute('aria-label')).toContain(SHOWN);
    act(() => root.unmount());
    document.body.replaceChildren();
  });
  it('on a flow\'s page and where stopping one task is asked', () => {
    const AT = Date.UTC(2026, 11, 11);
    const taken = task({ status: 'claimed', owner: 'Ada', flowRun: demoFlowRuns().get(1) });
    expect(drawn(<FlowContext.Provider value={fixedFlowSource('p', AT)}><FlowPage board={board([taken])} /></FlowContext.Provider>)).toContain(SHOWN);
    const host = document.body.appendChild(document.createElement('div'));
    const root = createRoot(host);
    const flow = fixedFlowSource('p', AT).flow('p');
    act(() => root.render(<StopFlowDialog open flow={flow!} task={{ title: TEXT, holder: '' }} onCancel={() => {}} onStop={async () => {}} />));
    expect(document.body.textContent?.replace(/[\u2068\u2069]/g, '')).toContain(SHOWN);
    act(() => root.unmount());
    document.body.replaceChildren();
  });
});
