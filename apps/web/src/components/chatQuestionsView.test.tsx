// @vitest-environment jsdom
// t-16198: the person's own questions, as bars beside a wide conversation and as a list everywhere else.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { AgentTileModel } from '../model';
import type { ChatLine, ChatSource } from '../net/chat';
import { questionsAsk } from '../net/historyAsk';
import { questions } from '../net/chatQuestions';
import { transcript } from '../net/transcript';
import { QuestionBars } from './ChatQuestions';
import { PromptBox } from './PromptBox';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
let host: HTMLElement;
let root: Root;
beforeEach(() => { host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });
const agent = { id: 'n/a', name: 'a', accent: '#fff', machine: 'm', workspace: '/w', state: 'idle', preview: '', terminal: false } as unknown as AgentTileModel;
const user = (id: number, text: string): ChatLine => ({ id, atMs: 1000 * id, role: 'user', kind: 'text', text, path: '' });
const read = (id: number): ChatLine => ({ id, atMs: 1000 * id, role: 'agent', kind: 'tool', text: '{"tool":"Read","arguments":{"file_path":"a.ts"}}', path: '', status: 'completed' });
const reply = (id: number, text: string): ChatLine => ({ id, atMs: 1000 * id, role: 'agent', kind: 'text', text, path: '' });
const bars = (lines: ChatLine[], reveal = vi.fn()) => {
  const items = transcript(lines);
  act(() => root.render(<QuestionBars items={{ current: items }} list={questions(items)} log={{ current: null }} reveal={reveal} />));
  return { reveal, all: [...host.querySelectorAll<HTMLButtonElement>('button')] };
};
const card = () => host.querySelector('[data-question-card]')?.textContent;

describe('the bars', () => {
  it('stand for one question each, name the one with the focus with its steps and time, and go to it on a press', () => {
    const { all, reveal } = bars([user(1, 'first?'), read(2), read(3), reply(5, 'yes'), user(8, 'second?')]);
    expect(all.map((b) => b.getAttribute('aria-label'))).toEqual(['first?', 'second?']);
    expect(all.filter((b) => b.tabIndex === 0)).toHaveLength(1);
    act(() => all[0]?.focus());
    expect(card()).toMatch(/^first\?.* · 2 steps · 4\.0 s$/);
    act(() => { all[0]?.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown', bubbles: true })); });
    expect(document.activeElement).toBe(all[1]);
    expect(card()).toContain('second?');
    act(() => all[1]?.click());
    expect(reveal).toHaveBeenCalledWith('u8');
    act(() => { all[1]?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })); });
    expect(card()).toBeUndefined();
  });

  it('are never more than 24: more questions share a bar, which says how many', () => {
    const { all } = bars(Array.from({ length: 60 }, (_, i) => user(i + 1, `q${i + 1}`)));
    expect(all).toHaveLength(20);
    expect(all[1]?.getAttribute('aria-label')).toBe('q4, 2 more');
  });
});

describe('the list', () => {
  const draw = (lines: ChatLine[], bar = true) => {
    const source: ChatSource = { connect(on) { on(lines, true); return { close() {} }; } };
    act(() => root.render(<PromptBox agent={agent} source={source} bar={bar} send={async () => true} />));
  };
  const open = () => host.querySelector<HTMLElement>('[data-question-list-open]');
  it('is offered from two questions up where the bars have no room, and closes on a choice', () => {
    draw([user(1, 'only one')]);
    expect(open()).toBeNull();
    act(() => root.unmount()); root = createRoot(host);
    draw([user(1, 'first?'), reply(2, 'yes'), user(3, 'second?')]);
    expect(host.querySelector('[data-question-bars]')).toBeNull(); // no width in jsdom
    act(() => open()?.click());
    const list = document.querySelector('[data-question-list]');
    expect([...list?.querySelectorAll('li') ?? []].map((l) => l.querySelector('span')?.textContent)).toEqual(['first?', 'second?']);
    act(() => list?.querySelector<HTMLElement>('li button')?.click());
    expect(document.querySelector('[data-question-list]')).toBeNull();
  });
  it('without the bar, opens when the menu of that agent asks', () => {
    draw([user(1, 'first?')], false);
    act(() => questionsAsk.ask('n/a'));
    expect(document.querySelector('[data-question-list]')?.textContent).toContain('first?');
  });
});
