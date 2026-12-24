// @vitest-environment jsdom
import { act, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { expect, it } from 'vitest';
import type { PromptSelection, SharedSource } from '../net/share';
import { PromptChoice } from './PromptChoice';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

it('filters by project and kind and edits only the selected copy', async () => {
  const item = { name: 'review', kind: 'system_prompt', hash: '0123456789ab',
    scope: { projectId: 'p', kinds: ['cli'] }, systemPrompt: { description: 'Review', text: 'Read the diff' } };
  const source = { list: async () => [item,
    { ...item, name: 'other', scope: { projectId: 'q', kinds: [] } },
    { ...item, name: 'tool', scope: { projectId: '', kinds: ['other'] } },
    { ...item, name: 'global', scope: { projectId: '', kinds: [] } },
  ] } as unknown as SharedSource;
  function Form() {
    const [value, change] = useState<PromptSelection>();
    return <PromptChoice source={source} project="p" kind="cli" value={value} change={change} disabled={false} />;
  }
  const host = document.createElement('div');
  const root = createRoot(host);
  await act(async () => root.render(<Form />));
  const select = host.querySelector('select')!;
  expect(Array.from(select.options, o => o.value)).toEqual(['', 'review', 'global']);
  const choose = (name: string) => act(() => {
    select.value = name;
    select.dispatchEvent(new Event('change', { bubbles: true }));
  });
  await choose('review');
  expect(host.querySelector('pre')?.textContent).toBe('Read the diff');
  await act(() => host.querySelector('input')!.click());
  expect(host.querySelector('textarea')?.value).toBe('Read the diff');
  await choose('global');
  expect(host.querySelector('textarea')).toBeNull();
  await choose('');
  expect(host.querySelector('pre')).toBeNull();
  await act(() => root.unmount());
});

it('suggests only a chosen public role revision and never selects it automatically', async () => {
  const item = { name: 'review', kind: 'system_prompt', hash: '0123456789ab', signer: 'device', issuedMs: 1,
    scope: { projectId: '', kinds: [] }, systemPrompt: { description: 'Review', text: 'Read the diff' } };
  const host = document.createElement('div');
  const root = createRoot(host);
  const show = async (project = 'p', role = 'leader', issuedMs = 1) => {
    const source = { list: async () => [{ ...item, issuedMs }] } as unknown as SharedSource;
    function Form() {
      const [value, change] = useState<PromptSelection>();
      return <PromptChoice source={source} role={role} project={project} kind="cli" value={value} change={change} disabled={false} />;
    }
    await act(async () => root.render(<Form />));
    const select = host.querySelector('select')!;
    expect(select.value).toBe('');
    return select;
  };
  const select = await show();
  await act(() => {
    select.value = 'review';
    select.dispatchEvent(new Event('change', { bubbles: true }));
  });
  await act(() => host.querySelectorAll('input')[1]!.click());
  await act(() => host.querySelector('input')!.click());
  expect(host.querySelectorAll('input')).toHaveLength(1);
  expect((await show()).options[1]!.text).toContain('review · ');
  expect((await show('q')).options[1]!.text).toBe('review');
  expect((await show('p', 'developer')).options[1]!.text).toBe('review');
  expect((await show('p', 'leader', 2)).options[1]!.text).toBe('review');
  await act(() => root.unmount());
  localStorage.removeItem('role-prompt-v1.' + JSON.stringify(['p', 'cli', 'leader']));
});

it('clears failed state when source, project, or kind changes and loads again (F516909)', async () => {
  const item = { name: 'review', kind: 'system_prompt', hash: '0123456789ab',
    scope: { projectId: 'p2', kinds: ['cli'] }, systemPrompt: { description: 'Review', text: 'Read the diff' } };
  const failing = { list: async () => { throw new Error('offline'); } } as unknown as SharedSource;
  const ok = { list: async () => [item] } as unknown as SharedSource;
  const host = document.createElement('div');
  const root = createRoot(host);
  await act(async () => root.render(<PromptChoice source={failing} project="p1" kind="cli" change={() => {}} disabled={false} />));
  expect(host.querySelector('[role="status"]')).not.toBeNull();
  await act(async () => root.render(<PromptChoice source={ok} project="p2" kind="cli" change={() => {}} disabled={false} />));
  expect(host.querySelector('[role="status"]')).toBeNull();
  expect(host.querySelector('select')).not.toBeNull();
  await act(() => root.unmount());
});

it('clears saveFailed when role or project changes (F516994)', async () => {
  const item = { name: 'review', kind: 'system_prompt' as const, hash: '0123456789ab',
    scope: { projectId: '', kinds: [] }, issuedMs: 1, signer: 'dev-1', refused: [],
    systemPrompt: { description: 'Review', text: 'Read the diff' } };
  const source = { list: async () => [item] } as unknown as SharedSource;
  const host = document.createElement('div');
  const root = createRoot(host);
  const origSetItem = Storage.prototype.setItem;
  Storage.prototype.setItem = () => { throw new Error('quota'); };
  try {
    await act(async () => root.render(<PromptChoice source={source} role="leader" project="p1" kind="cli" value={{ item }} change={() => {}} disabled={false} />));
    await act(async () => host.querySelectorAll<HTMLInputElement>('input[type="checkbox"]')[1]!.click());
    expect(host.querySelector('[role="alert"]')).not.toBeNull();
    await act(async () => root.render(<PromptChoice source={source} role="developer" project="p1" kind="cli" value={{ item }} change={() => {}} disabled={false} />));
    expect(host.querySelector('[role="alert"]')).toBeNull();
  } finally {
    Storage.prototype.setItem = origSetItem;
    await act(() => root.unmount());
  }
});

it('shows scoped system prompts when projectId differs by case or .git suffix', async () => {
  const item = { name: 'prompt-a', kind: 'system_prompt' as const, hash: 'h',
    scope: { projectId: 'github.com/org/repo#1', kinds: [] }, issuedMs: 1, signer: 'owner', refused: [],
    systemPrompt: { description: 'Desc', text: 'Be helpful' } };
  const source = { list: async () => [item] } as unknown as SharedSource;
  const host = document.createElement('div');
  const root = createRoot(host);
  await act(async () => root.render(<PromptChoice source={source} project="github.com/Org/Repo.git#1" kind="codex" change={() => {}} disabled={false} />));
  expect(host.textContent).toContain('prompt-a');
  await act(() => root.unmount());
});

it('only restores a private edit when requested for the same helper and revision', async () => {
  const item = { name: 'review', kind: 'system_prompt', hash: 'original',
    scope: { projectId: 'p', kinds: ['cli'] }, systemPrompt: { description: 'Review', text: 'Read the diff' } };
  const source = { list: async () => [item] } as unknown as SharedSource;
  function Form({ scope }: { scope: string }) {
    const [value, change] = useState<PromptSelection>();
    return <PromptChoice source={source} project="p" kind="cli" draftScope={scope} value={value} change={change} disabled={false} />;
  }
  const host = document.createElement('div');
  const root = createRoot(host);
  const open = async (scope: string) => {
    await act(async () => root.render(<Form key={scope} scope={scope} />));
    const select = host.querySelector('select')!;
    expect(select.value).toBe('');
    await act(async () => { select.value = 'review'; select.dispatchEvent(new Event('change', { bubbles: true })); });
    expect(host.querySelector('textarea')).toBeNull();
  };
  await open('a');
  act(() => host.querySelector('input')!.click());
  const field = host.querySelector('textarea')!;
  act(() => {
    Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!.call(field, 'My private edit');
    field.dispatchEvent(new Event('input', { bubbles: true }));
  });
  await open('b');
  expect(host.querySelector('[data-prompt-draft]')).toBeNull();
  item.hash = 'another';
  await open('a');
  expect(host.querySelector('[data-prompt-draft]')).toBeNull();
  item.hash = 'original';
  await open('b');
  await open('a');
  expect(host.querySelector('[data-prompt-draft]')).not.toBeNull();
  act(() => host.querySelector<HTMLButtonElement>('[data-prompt-draft] button')!.click());
  expect(host.querySelector('textarea')?.value).toBe('My private edit');
  act(() => host.querySelector('input')!.click());
  await open('b');
  await open('a');
  expect(host.querySelector('[data-prompt-draft]')).toBeNull();
  act(() => root.unmount());
});
