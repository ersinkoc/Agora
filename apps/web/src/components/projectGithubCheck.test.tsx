// @vitest-environment jsdom
import { ProjectGitHubContext } from './boardContexts';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { agora } from '../gen/agora.js';
import { setLanguage, t } from '../i18n';
import type { CommandBody } from '../net/live';
import { ProjectGitHub } from './ProjectGitHub';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
const start = Date.UTC(2026, 11, 6, 12);
let host: HTMLElement;
let root: Root;
beforeEach(() => {
  vi.useFakeTimers(); vi.setSystemTime(start); setLanguage('en');
  host = document.createElement('div'); document.body.append(host); root = createRoot(host);
});
afterEach(() => { act(() => root.unmount()); host.remove(); vi.useRealTimers(); });

const checkButton = () => [...host.querySelectorAll('button')].find((b) => b.textContent === t('github-check-now'))!;
const queued = () => [...host.querySelectorAll('[role=status]')].some((el) => el.textContent === t('github-check-queued'));
const advance = async (ms: number) => { await act(async () => { await vi.advanceTimersByTimeAsync(ms); }); };
const page = (checkedAtMs: number, title: string, state = agora.v1.GitHubPollState.GIT_HUB_POLL_STATE_CURRENT): agora.v1.CommandOk.$Properties => ({
  projectGithub: { online: true, canRefresh: true, summary: { repository: 'sample/example', checkedAtMs, state, issues: [{ number: 1, title }] } },
});
async function open() {
  const original = page(start, 'Old issue title');
  let response = original;
  let acknowledge!: (value: agora.v1.CommandOk.$Properties) => void;
  const receipt = new Promise<agora.v1.CommandOk.$Properties>((resolve) => { acknowledge = resolve; });
  const command = vi.fn(async (_node: string, body: CommandBody) => body.projectGithubGet?.refresh ? receipt : response);
  await act(async () => root.render(<ProjectGitHubContext.Provider value={{ command, live: true }}><ProjectGitHub projectId="project" /></ProjectGitHubContext.Provider>));
  expect(host.textContent).toContain('Old issue title');
  await advance(14_999);
  act(() => checkButton().click());
  expect(command).toHaveBeenLastCalledWith('', { projectGithubGet: { projectId: 'project', refresh: true } });
  expect(checkButton().disabled).toBe(true);
  return {
    nextPage: (value: agora.v1.CommandOk.$Properties) => { response = value; },
    ack: () => act(async () => { acknowledge(original); }), // the hub returns its snapshot from before it routed the check
  };
}

describe('Check now in the GitHub tab', () => {
  it.each([
    ['the successful check time', page(start + 14_999, 'Updated issue title')],
    ['the poll status only', page(start, 'Updated issue title', agora.v1.GitHubPollState.GIT_HUB_POLL_STATE_RATE_LIMITED)],
  ] as const)('does not put the queued notice back if a poll already advanced %s', async (_label, updated) => {
    const { nextPage, ack } = await open();
    nextPage(updated);
    await advance(1);
    expect(host.textContent).toContain('Updated issue title');
    expect(checkButton().disabled).toBe(true);
    await ack();
    expect(checkButton().disabled).toBe(false);
    expect(queued()).toBe(false);
  });

  it('still shows a queued check if only an unchanged poll was seen, and clears it on new results', async () => {
    const { nextPage, ack } = await open();
    await advance(1);
    expect(host.textContent).toContain('Old issue title');
    await ack();
    expect(queued()).toBe(true);
    nextPage(page(start + 20_000, 'Updated issue title'));
    await advance(15_000);
    expect(host.textContent).toContain('Updated issue title');
    expect(queued()).toBe(false);
  });
});

describe('Retry a failed GitHub page read', () => {
  const retry = () => [...host.querySelectorAll('button')].find((b) => b.textContent === t('changes-retry'));
  it('only rereads the page and replaces the old retry timer', async () => {
    let finish!: (value: agora.v1.CommandOk.$Properties) => void;
    const pending = new Promise<agora.v1.CommandOk.$Properties>((resolve) => { finish = resolve; });
    const command = vi.fn(async (_node: string, _body: CommandBody) => pending).mockRejectedValueOnce(new Error());
    await act(async () => root.render(<ProjectGitHubContext.Provider value={{ command, live: true }}><ProjectGitHub projectId="p" /></ProjectGitHubContext.Provider>));
    expect(host.textContent).toContain(t('github-unavailable'));
    await advance(14_999);
    const button = retry()!;
    button.focus();
    await act(async () => button.click());
    expect(document.activeElement).toBe(button);
    expect(button.getAttribute('aria-busy')).toBe('true');
    act(() => button.click());
    expect(host.textContent).toContain(t('github-loading'));
    await advance(1);
    expect(command.mock.calls).toEqual(Array(2).fill(['', { projectGithubGet: { projectId: 'p' } }]));
    await act(async () => finish(page(start, 'Now visible')));
    expect(host.textContent).toContain('Now visible');
    await advance(15_000);
    expect(command).toHaveBeenCalledTimes(3);
  });

  it('keeps focus and the same retry button during and after a failed automatic read', async () => {
    let fail!: () => void;
    const pending = new Promise<never>((_, reject) => { fail = () => reject(new Error()); });
    const command = vi.fn(async () => pending).mockRejectedValueOnce(new Error());
    await act(async () => root.render(<ProjectGitHubContext.Provider value={{ command, live: true }}><ProjectGitHub projectId="p" /></ProjectGitHubContext.Provider>));
    const button = retry()!;
    button.focus();
    await advance(15_000);
    expect(command).toHaveBeenCalledTimes(2);
    expect(retry()).toBe(button);
    expect(document.activeElement).toBe(button);
    await act(async () => fail());
    expect(retry()).toBe(button);
    expect(document.activeElement).toBe(button);
  });

  it('offers no retry offline and reads again on reconnect', async () => {
    const command = vi.fn(async () => page(start, 'Reconnected')).mockRejectedValueOnce(new Error());
    const show = (live: boolean) => act(async () => root.render(
      <ProjectGitHubContext.Provider value={{ command, live }}><ProjectGitHub projectId="p" /></ProjectGitHubContext.Provider>,
    ));
    await show(true);
    expect(retry()).toBeTruthy();
    await show(false);
    expect(retry()).toBeUndefined();
    expect(host.textContent).toContain(t('github-offline'));
    await advance(15_000);
    expect(command).toHaveBeenCalledTimes(1);
    await show(true);
    expect(host.textContent).toContain('Reconnected');
  });
});
