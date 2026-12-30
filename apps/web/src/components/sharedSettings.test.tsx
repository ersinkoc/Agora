// @vitest-environment jsdom
// Settings → Shared (ADR-0122): what each machine refused is said in words on the item, a publish signs exactly what the form shows, a
// form the rules refuse is never sent, an address warns before it is shared, and a removal is asked first.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import { sharedSourceFor, type ShareItemDef, type ShareScopeDef, type SharedItem, type SharedResult, type SharedSource } from '../net/share';
import { clearReloadDrafts } from '../net/reloadDrafts';
import { CommandError } from '../net/live';
import { draftItem, knownKindChoices, SharedSettings, skillFile, skillInstructions, type SharedKind } from './SharedSettings';
import { readKnown } from '../net/agentKinds';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const docs: SharedItem = {
  name: 'docs-search', kind: 'mcp_server', hash: 'a1', issuedMs: 1000, signer: 'web-1', scope: { projectId: '', kinds: [] },
  mcp: { command: 'npx', args: ['-y', 'docs-mcp'], env: [{ name: 'DOCS_TOKEN', value: '{secret:docs}' }], url: '', headers: [] },
  refused: [{ node: 'n-blackview', code: 'share.refused', reason: 'secret_not_allowed' }, { node: 'n-win', code: 'share.refused', reason: 'signature' }],
};

function fake(items: SharedItem[]) {
  const published: { item: ShareItemDef; scope: ShareScopeDef; after?: number }[] = [];
  const removed: string[] = [];
  const source: SharedSource = {
    list: vi.fn(async () => items),
    publish: vi.fn(async (item, scope, after) => { published.push({ item, scope, after }); return { ok: true as const }; }),
    remove: vi.fn(async (item) => { removed.push(item.name); return { ok: true as const }; }),
  };
  return { source, published, removed };
}

let root: Root;
let host: HTMLDivElement;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const KINDS: SharedKind[] = [{ kind: 'claude-code', label: 'Claude Code' }, { kind: 'codex', label: 'Codex' }, { kind: 'opencode-acp', label: 'opencode' }];
async function render(source: SharedSource, canSign = true, kinds: readonly SharedKind[] = KINDS, linkLive?: boolean, onLateFailure = vi.fn()) {
  await act(async () => {
    root.render(<SharedSettings source={source} onLateFailure={onLateFailure} canSign={canSign} machineName={(id) => id.replace('n-', '')} projects={[{ projectId: 'p1', label: 'login-fix' }]} kinds={kinds}
      {...(linkLive === undefined ? {} : { linkLive })} />);
  });
}
const button = (text: string) => [...document.querySelectorAll('button')].find((b) => b.textContent?.trim() === text || b.getAttribute('aria-label') === text);
async function click(el: Element | undefined) { expect(el).toBeTruthy(); await act(async () => { (el as HTMLElement).click(); }); }
async function type(label: string, value: string) {
  const input = [...host.querySelectorAll('input, textarea')].find((i) => host.querySelector(`label[for="${i.id}"]`)?.textContent === label) as HTMLInputElement;
  expect(input, label).toBeTruthy();
  const proto = input instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
  await act(async () => {
    Object.getOwnPropertyDescriptor(proto, 'value')?.set?.call(input, value);
    input.dispatchEvent(new Event('input', { bubbles: true }));
  });
}

describe('Settings → Shared', () => {
  it("says on the item, in words, why each machine does not give it to its agents", async () => {
    await render(fake([docs]).source);
    const text = host.textContent ?? '';
    expect(text).toContain('npx -y docs-mcp');
    expect(text).toContain('Every project');
    expect(text).toContain('Refused on 2 machines');
    expect(text).toContain("blackview: this machine does not let that secret go to shared servers (its policy's share.secrets)");
    expect(text).toContain('win: this machine does not trust the device that published it');
  });

  it('signs and shares what the form says, for the chosen project, and lists it again', async () => {
    const f = fake([]);
    await render(f.source);
    expect(host.textContent).toContain('Nothing is shared yet');
    await click(button('Add'));
    await type('Name', 'pg-schema');
    await type('Program', 'uvx');
    await type('Arguments', 'pg-schema-mcp\n--read-only\n');
    await type('Environment', 'PGHOST=db.local');
    await act(async () => {
      const select = host.querySelector('select') as HTMLSelectElement;
      select.value = 'p1';
      select.dispatchEvent(new Event('change', { bubbles: true }));
    });
    await click(button('Sign and share'));
    expect(f.published).toEqual([{
      item: { name: 'pg-schema', kind: 'mcp_server', mcp: { command: 'uvx', args: ['pg-schema-mcp', '--read-only'], env: [{ name: 'PGHOST', value: 'db.local' }], url: '', headers: [] } },
      scope: { projectId: 'p1', kinds: [] }, after: undefined,
    }]);
    expect(f.source.list).toHaveBeenCalledTimes(2);
    expect(host.querySelector('form')).toBeNull();
  });

  it('warns before an address is shared, and about a secret it names', async () => {
    await render(fake([]).source);
    await click(button('Add'));
    await click(button('An address'));
    expect(host.textContent).toContain('Agents may send your code there');
    expect(host.textContent).not.toContain('Each machine decides about the secret');
    await type('Headers', 'Authorization: Bearer {secret:issues}');
    expect(host.textContent).toContain('Each machine decides about the secret');
  });

  it('never sends a form the rules refuse, and says what to fix', async () => {
    const f = fake([]);
    await render(f.source);
    await click(button('Add'));
    await type('Name', 'Bad Name');
    await click(button('Sign and share'));
    expect(host.querySelector('[role="alert"]')?.textContent).toContain('lowercase letters');
    expect(f.published).toEqual([]);
  });

  it('a change is signed after the word it replaces; a removal is asked first', async () => {
    const f = fake([docs]);
    await render(f.source);
    await click(button('Change'));
    await click(button('Sign and share the change'));
    expect(f.published[0]?.after).toBe(1000);
    await click(button('Remove docs-search'));
    expect(f.removed).toEqual([]);
    await click(button('Stop sharing'));
    expect(f.removed).toEqual(['docs-search']);
  });

  // t-13635 row 5: a publish or a removal whose answer was lost may have been done. It says so, keeps the form, and the list is read again
  // once the link is back (at once when the link never went).
  it('keeps the unanswered mark of a lost answer, and only of one', async () => {
    const keys = await crypto.subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, false, ['sign', 'verify']) as CryptoKeyPair;
    const device = { id: 'web-1', keys, publicKeyHex: '' };
    const item: ShareItemDef = { name: 'x', kind: 'system_prompt', systemPrompt: { description: 'd', text: 't' } };
    const via = (e: unknown) => sharedSourceFor(async () => { throw e; }, device).publish(item, { projectId: '', kinds: [] });
    expect(await via(new CommandError('node.offline', {}, true))).toMatchObject({ ok: false, unanswered: true });
    expect(await via(new CommandError('node.timeout'))).toMatchObject({ ok: false, unanswered: true });
    expect(await via(new CommandError('node.offline'))).not.toHaveProperty('unanswered', true);
    expect(await via(new CommandError('share.refused', { reason: 'older' }))).not.toHaveProperty('unanswered', true);
  });

  it('says a change whose answer was lost may have been made, keeps the form, and reads the list again when the link is back', async () => {
    const f = fake([docs]);
    f.source.publish = vi.fn(async () => ({ ok: false as const, code: 'node.offline', unanswered: true }));
    await render(f.source, true, KINDS, true);
    await click(button('Change'));
    await act(async () => { await render(f.source, true, KINDS, false); });
    await click(button('Sign and share the change'));
    const said = host.querySelector('[role="alert"], [role="status"]')?.textContent;
    expect(said).toBe(t('shared-error-lost'));
    expect(t('shared-error-lost')).not.toBe('shared-error-lost');
    expect(host.querySelector('form')).not.toBeNull();
    const reads = vi.mocked(f.source.list).mock.calls.length;
    await render(f.source, true, KINDS, false);
    expect(f.source.list).toHaveBeenCalledTimes(reads);
    await render(f.source, true, KINDS, true);
    expect(f.source.list).toHaveBeenCalledTimes(reads + 1);
    // The form the person was changing stays open over the read.
    expect(host.querySelector('form')).not.toBeNull();
  });

  it('reads nothing over a link that went while the change was out, keeps the list, and reads once when it is back', async () => {
    const f = fake([docs]);
    let answer: (r: { ok: false; code: string; unanswered: true }) => void = () => {};
    f.source.publish = vi.fn(() => new Promise<SharedResult>((resolve) => { answer = resolve; }));
    await render(f.source, true, KINDS, true);
    await click(button('Change'));
    await click(button('Sign and share the change'));
    const reads = vi.mocked(f.source.list).mock.calls.length;
    await render(f.source, true, KINDS, false);
    await act(async () => { answer({ ok: false, code: 'node.offline', unanswered: true }); });
    expect(f.source.list).toHaveBeenCalledTimes(reads);
    expect(host.textContent).toContain('docs-search');
    await render(f.source, true, KINDS, true);
    expect(f.source.list).toHaveBeenCalledTimes(reads + 1);
  });

  it('keeps a list already shown when a read again fails', async () => {
    const f = fake([docs]);
    await render(f.source, true, KINDS, false);
    vi.mocked(f.source.list).mockRejectedValueOnce(new Error('offline'));
    await render(f.source, true, KINDS, true);
    expect(host.textContent).toContain('docs-search');
  });

  it('reads the list again at once after a lost answer while the link stayed', async () => {
    const f = fake([docs]);
    f.source.remove = vi.fn(async () => ({ ok: false as const, code: 'node.timeout', unanswered: true }));
    await render(f.source, true, KINDS, true);
    const reads = vi.mocked(f.source.list).mock.calls.length;
    await click(button('Remove docs-search'));
    await click(button('Stop sharing'));
    expect(host.querySelector('[role="alert"], [role="status"]')?.textContent).toBe(t('shared-error-lost'));
    expect(f.source.list).toHaveBeenCalledTimes(reads + 1);
  });

  it('focuses Add while a Stop sharing request disables the row actions', async () => {
    const { source } = fake([docs]);
    source.remove = () => new Promise<never>(() => {});
    await render(source);
    const opener = button('Remove docs-search')!;
    opener.focus();
    await click(opener);
    await click(button('Stop sharing'));
    expect(opener.disabled).toBe(true);
    await vi.waitFor(() => expect(document.activeElement).toBe(button('Add')));
  });

  it('without a device key shows the list and offers no change', async () => {
    await render(fake([docs]).source, false);
    expect(button('Add')).toBeUndefined();
    expect(button('Change')).toBeUndefined();
    expect(host.textContent).toContain('docs-search');
  });
});

describe('draftItem', () => {
  const base = { name: 'x', runs: 'program' as const, command: 'npx', args: '', env: '', url: '', headers: '', projectId: '', description: '', instructions: '', otherFiles: [], kinds: [] as string[] };
  it('keeps a prompt separate from skill files and bounds its signed UTF-8 bytes', () => {
    const prompt = { ...base, runs: 'prompt' as const, description: 'Review', instructions: 'Review syntax.' };
    expect(draftItem(prompt)).toEqual({ name: 'x', kind: 'system_prompt', systemPrompt: { description: 'Review', text: 'Review syntax.' } });
    expect(draftItem({ ...prompt, instructions: 'é'.repeat(4097) })).toBe('shared-prompt-size');
    expect(draftItem({ ...prompt, instructions: 'one\u202etwo' })).toBe('shared-check-hidden');
  });
  it('keeps a secret off the command line and an address to https', () => {
    expect(draftItem({ ...base, args: '--token={secret:t}' })).toBe('shared-check-args-secret');
    expect(draftItem({ ...base, command: 'rm\u202e -rf' })).toBe('shared-check-hidden');
    expect(draftItem({ ...base, args: 'pkg\u200b' })).toBe('shared-check-hidden');
    expect(draftItem({ ...base, env: 'A=\u2066x' })).toBe('shared-check-hidden');
    expect(draftItem({ ...base, runs: 'address', url: 'https://a.example', headers: 'H: \ufeffv' })).toBe('shared-check-hidden');
    expect(draftItem({ ...base, args: 'one\ntwo' })).toMatchObject({ mcp: { args: ['one', 'two'] } });
    expect(draftItem({ ...base, args: 'one\ttwo' })).toBe('shared-check-hidden');
    expect(draftItem({ ...base, env: 'A=x\ty' })).toBe('shared-check-hidden');
    expect(draftItem({ ...base, runs: 'address', url: 'https://a.example', headers: 'H: v\tX' })).toBe('shared-check-hidden');
    expect(draftItem({ ...base, env: 'NO_SEPARATOR' })).toBe('shared-check-env');
    const skill = { ...base, runs: 'skill' as const, description: 'd', instructions: 'i' };
    expect(draftItem({ ...skill, name: 'nul' })).toBe('shared-check-skill-name');
    expect(draftItem({ ...skill, name: 'com1' })).toBe('shared-check-skill-name');
    expect(draftItem({ ...skill, name: 'console' })).toMatchObject({ name: 'console' });
    expect(draftItem({ ...base, name: 'nul' })).toMatchObject({ name: 'nul' });
    expect(draftItem({ ...base, runs: 'address', url: 'http://plain.example' })).toBe('shared-check-url');
    expect(draftItem({ ...base, runs: 'address', url: 'https://ok.example/mcp', headers: 'A: 1\nA: 2' })).toBe('shared-check-headers');
    expect(draftItem({ ...base, runs: 'address', url: 'https://ok.example/mcp', command: 'ignored' })).toEqual({
      name: 'x', kind: 'mcp_server', mcp: { command: '', args: [], env: [], url: 'https://ok.example/mcp', headers: [] },
    });
  });

  // ADR-0122 step 5: a skill is its description and instructions, written as a SKILL.md in the open skill format; the files beside it
  // stay as they were, and what would not show, or is too long, is refused before anything is signed.
  it('makes a skill from its description and instructions, and refuses what the rules refuse', () => {
    const skill = { ...base, name: 'review', runs: 'skill' as const, description: 'when reviewing', instructions: 'cite the file\r\n\tthen the line' };
    const made = draftItem(skill);
    expect(made).toEqual({ name: 'review', kind: 'skill', skill: { description: 'when reviewing', files: [{ path: 'SKILL.md', content: skillFile('review', 'when reviewing', 'cite the file\n\tthen the line') }] } });
    expect(skillFile('review', 'a "b": c', 'do')).toBe('---\nname: review\ndescription: "a \\"b\\": c"\n---\n\ndo');
    expect(skillInstructions(skillFile('review', 'x', 'line one\n---\nline two'))).toBe('line one\n---\nline two');
    expect(skillInstructions('no header')).toBe('no header');
    expect(skillInstructions('---\r\nname: r\r\n---\r\n\r\ndo')).toBe('do');
    expect(draftItem({ ...skill, otherFiles: Array.from({ length: 64 }, (_, i) => ({ path: `f${i}.md`, content: 'x' })) })).toBe('shared-check-files');
    const kept = draftItem({ ...skill, otherFiles: [{ path: 'refs/a.md', content: 'a' }, { path: 'skill.md', content: 'old' }] });
    expect(typeof kept !== 'string' && kept.skill?.files.map((f) => f.path)).toEqual(['SKILL.md', 'refs/a.md']);
    expect(draftItem({ ...skill, description: ' ' })).toBe('shared-check-description');
    expect(draftItem({ ...skill, description: 'x'.repeat(513) })).toBe('shared-check-description');
    expect(draftItem({ ...skill, description: 'a\nb' })).toBe('shared-check-description');
    expect(draftItem({ ...skill, instructions: '  \n' })).toBe('shared-check-instructions');
    expect(draftItem({ ...skill, instructions: 'do\u202e this' })).toBe('shared-check-hidden');
    expect(draftItem({ ...skill, instructions: 'do\u001b[2J' })).toBe('shared-check-hidden');
    expect(draftItem({ ...skill, instructions: 'x'.repeat(1024 * 1024) })).toBe('shared-check-size');
  });
});


// t-6780 (ADR-0122 decision 3): an item limited to some kinds of agent, and files beside SKILL.md.
const kindButton = (kind: string) => host.querySelector(`[data-shared-kinds] button[data-kind="${kind}"]`) as HTMLButtonElement | null;
async function pickFiles(files: File[]) {
  const input = host.querySelector('[data-skill-file-input]') as HTMLInputElement;
  expect(input).toBeTruthy();
  await act(async () => {
    Object.defineProperty(input, 'files', { value: files, configurable: true });
    input.dispatchEvent(new Event('change', { bubbles: true }));
  });
  await act(async () => { await Promise.resolve(); });
}
const file = (name: string, text: string | Uint8Array) => new File([text as BlobPart], name);
async function startSkill(f: ReturnType<typeof fake>) {
  await render(f.source);
  await click(button('Add'));
  await type('Name', 'review-notes');
  await click(button('A skill'));
  await type('When to use it', 'when reviewing a change');
  await type('Instructions', 'Read the diff first.');
}

describe('Settings → Shared: the kinds an item is limited to', () => {
  it('shares with every kind when none is chosen, and says so', async () => {
    const f = fake([]);
    await render(f.source);
    await click(button('Add'));
    await type('Name', 'pg');
    await type('Program', 'uvx');
    expect(host.textContent).toContain('Every kind of agent that can use it');
    await click(button('Sign and share'));
    expect(f.published[0]?.scope).toEqual({ projectId: '', kinds: [] });
  });

  it('signs the chosen kinds into the scope, in the order chosen, and a second press takes one out', async () => {
    const f = fake([]);
    await render(f.source);
    await click(button('Add'));
    await type('Name', 'pg');
    await type('Program', 'uvx');
    await click(kindButton('codex') as Element);
    await click(kindButton('claude-code') as Element);
    expect(kindButton('codex')?.getAttribute('aria-pressed')).toBe('true');
    expect(host.textContent).toContain('Only the kinds chosen get it');
    await click(kindButton('codex') as Element);
    await click(button('Sign and share'));
    expect(f.published[0]?.scope).toEqual({ projectId: '', kinds: ['claude-code'] });
  });

  it('an item already limited shows its kinds on the list, loads them into the form, and keeps them when changed', async () => {
    const limited: SharedItem = { ...docs, name: 'only-codex', hash: 'c1', scope: { projectId: '', kinds: ['codex', 'gone-agent'] }, refused: [] };
    const f = fake([limited]);
    await render(f.source);
    expect(host.textContent).toContain('Only Codex, gone-agent');
    await click(button('Change'));
    expect(kindButton('codex')?.getAttribute('aria-pressed')).toBe('true');
    // A kind no machine lists any more stays in the form (so a change does not drop it unseen) and can be taken out.
    expect(kindButton('gone-agent')?.getAttribute('aria-pressed')).toBe('true');
    await click(kindButton('gone-agent') as Element);
    await click(button('Sign and share the change'));
    expect(f.published[0]?.scope).toEqual({ projectId: '', kinds: ['codex'] });
    expect(f.published[0]?.after).toBe(1000);
  });

  it('lists the kinds machines reported (never a plain terminal), named once, in name order', () => {
    const known = readKnown({ getItem: () => JSON.stringify({
      a: { atMs: 1, kinds: [{ kind: 'shell', name: 'Terminal', installed: true, level: 1 }, { kind: 'codex', name: 'Codex', installed: true, level: 2 }, { kind: 'claude-code', name: 'Claude Code', installed: false, level: 2 }] },
      b: { atMs: 2, kinds: [{ kind: 'codex', name: 'Codex', installed: false, level: 2 }, { kind: 'wrongstack-acp', name: 'WrongStack', installed: true, level: 3 }] },
    }) });
    expect(knownKindChoices(known).map((k) => k.kind)).toEqual(['claude-code', 'codex', 'wrongstack-acp']);
  });
});

describe('Settings → Shared: files beside SKILL.md', () => {
  it('adds a file from the person\'s disk, shows it with its size, signs it with the skill, and can take it out', async () => {
    const f = fake([]);
    await startSkill(f);
    await pickFiles([file('checklist.md', 'one\r\ntwo\r\n'), file('run.sh', '#!/bin/sh\n')]);
    expect(host.textContent).toContain('checklist.md');
    expect(host.textContent).toContain('10 bytes');
    await click(button('Add files'));
    await pickFiles([file('notes.txt', 'n')]);
    await click(button('Remove checklist.md'));
    expect(host.textContent).not.toContain('checklist.md');
    await click(button('Sign and share'));
    const sent = f.published[0]?.item.skill?.files ?? [];
    expect(sent.map((x) => x.path)).toEqual(['SKILL.md', 'run.sh', 'notes.txt']);
    expect(sent[2]?.content).toBe('n');
  });

  it('writes line ends as \\n and replaces a file added twice under the same name, whatever its case', async () => {
    const f = fake([]);
    await startSkill(f);
    await pickFiles([file('Guide.md', 'a\r\nb')]);
    await pickFiles([file('guide.md', 'new')]);
    await click(button('Sign and share'));
    const sent = f.published[0]?.item.skill?.files ?? [];
    expect(sent.map((x) => [x.path, x.content])).toEqual([['SKILL.md', expect.any(String)], ['guide.md', 'new']]);
  });

  it('refuses in words a name every machine cannot write, SKILL.md again, text that is not UTF-8 and one with a hidden character, and sends none of them', async () => {
    const f = fake([]);
    await startSkill(f);
    await pickFiles([file('con.txt', 'x')]);
    expect(host.querySelector('[data-skill-files]')?.textContent).toContain('con.txt cannot be shared');
    await pickFiles([file('skill.md', 'x')]);
    expect(host.textContent).toContain('SKILL.md is written from the form above');
    await pickFiles([file('bin.dat', new Uint8Array([0xff, 0xfe, 0x00]))]);
    expect(host.textContent).toContain('bin.dat is not plain text');
    await pickFiles([file('hid.md', 'a\u202eb')]);
    expect(host.textContent).toContain('hid.md holds a character that does not show');
    await pickFiles([file('bad name.md', 'x')]);
    expect(host.textContent).toContain('bad name.md cannot be shared');
    await click(button('Sign and share'));
    expect((f.published[0]?.item.skill?.files ?? []).map((x) => x.path)).toEqual(['SKILL.md']);
  });

  it('keeps the files an existing skill has when it is changed, and lists them', async () => {
    const skill: SharedItem = { name: 'review', kind: 'skill', hash: 's1', issuedMs: 5, signer: 'web-1', scope: { projectId: '', kinds: [] }, refused: [],
      skill: { description: 'when reviewing', files: [{ path: 'SKILL.md', content: skillFile('review', 'when reviewing', 'Do it.') }, { path: 'extra/notes.md', content: 'keep me' }] } };
    const f = fake([skill]);
    await render(f.source);
    await click(button('Change'));
    expect(host.textContent).toContain('extra/notes.md');
    await click(button('Sign and share the change'));
    expect((f.published[0]?.item.skill?.files ?? []).map((x) => x.path)).toEqual(['SKILL.md', 'extra/notes.md']);
  });
});

describe('Settings → Shared: a skill limited to some kinds', () => {
  it('loads its kinds into the form when it is changed, and signs them again', async () => {
    const skill: SharedItem = { name: 'review', kind: 'skill', hash: 's2', issuedMs: 9, signer: 'web-1', scope: { projectId: 'p1', kinds: ['claude-code', 'opencode-acp'] }, refused: [],
      skill: { description: 'when reviewing', files: [{ path: 'SKILL.md', content: skillFile('review', 'when reviewing', 'Do it.') }] } };
    const f = fake([skill]);
    await render(f.source);
    expect(host.textContent).toContain('Only Claude Code, opencode');
    await click(button('Change'));
    expect(kindButton('claude-code')?.getAttribute('aria-pressed')).toBe('true');
    expect(kindButton('codex')?.getAttribute('aria-pressed')).toBe('false');
    await click(button('Sign and share the change'));
    expect(f.published[0]?.scope).toEqual({ projectId: 'p1', kinds: ['claude-code', 'opencode-acp'] });
  });
});

describe('the words about skills', () => {
  it('name every kind that loads skills, in English and Turkish', async () => {
    const f = fake([]);
    await render(f.source);
    await click(button('Add'));
    await click(button('A skill'));
    expect(host.textContent).toContain('Claude Code, Codex, opencode and WrongStack agents load skills');
    act(() => root.unmount());
    setLanguage('tr');
    root = createRoot(host);
    await render(f.source);
    await click(button('Ekle'));
    await click(button('Bir beceri'));
    expect(host.textContent).toContain('Claude Code, Codex, opencode ve WrongStack ajanları becerileri yükler');
  });

  it('drops stale skill file reads when the draft is cancelled or superseded', async () => {
    const f = fake([]);
    await render(f.source);
    await click(button('Add'));
    await click(button('A skill'));
    let resolveSlow!: (buf: ArrayBuffer) => void;
    const slowFile = new File([''], 'stale.txt', { type: 'text/plain' });
    Object.defineProperty(slowFile, 'arrayBuffer', {
      value: () => new Promise<ArrayBuffer>((res) => { resolveSlow = res; }),
    });
    const input = host.querySelector<HTMLInputElement>('input[data-skill-file-input]')!;
    await act(async () => {
      Object.defineProperty(input, 'files', { configurable: true, value: [slowFile] });
      input.dispatchEvent(new Event('change', { bubbles: true }));
    });
    await click(button('Cancel'));
    await click(button('Add'));
    await click(button('A skill'));
    await act(async () => {
      resolveSlow(new TextEncoder().encode('stale').buffer);
    });
    expect(host.textContent).not.toContain('stale.txt');
  });
});

it.each(['publish', 'remove'] as const)('reports a late %s failure after leaving Settings', async operation => {
  const { source } = fake([docs]);
  let finish!: (r: SharedResult) => void;
  source[operation] = () => new Promise<SharedResult>(resolve => { finish = resolve; });
  const report = vi.fn();
  await render(source, true, KINDS, true, report);
  await click(button(operation === 'publish' ? 'Change' : 'Remove docs-search'));
  await click(button(operation === 'publish' ? 'Sign and share the change' : 'Stop sharing'));
  act(() => root.render(null));
  await act(async () => { finish(operation === 'publish'
    ? { ok: false, code: 'share.refused', reason: 'older' }
    : { ok: false, code: 'node.timeout', unanswered: true }); });
  expect(report).toHaveBeenCalledExactlyOnceWith({ name: docs.name, key: operation === 'publish' ? 'shared-error-older' : 'shared-error-lost' });
});

it.each(['success', 'throw', 'sign-out'] as const)('handles a late removal after %s', async result => {
  const { source } = fake([docs]);
  let finish!: () => void;
  source.remove = () => new Promise<SharedResult>((resolve, reject) => {
    finish = () => result === 'success' ? resolve({ ok: true }) : reject(new Error());
  });
  const report = vi.fn();
  await render(source, true, KINDS, true, report);
  await click(button('Remove docs-search'));
  await click(button('Stop sharing'));
  act(() => root.render(null));
  if (result === 'sign-out') clearReloadDrafts();
  await act(async () => { finish(); });
  if (result === 'throw') expect(report).toHaveBeenCalledExactlyOnceWith({ name: docs.name, key: 'shared-error-other' });
  else expect(report).not.toHaveBeenCalled();
});

describe('keyboard focus in the shared item editor', () => {
  it.each(['Add', 'Change'])('opens on Name and returns to %s on Cancel', async action => {
    await render(fake([docs]).source);
    button(action)!.focus();
    await click(button(action));
    expect(document.activeElement === host.querySelector('input[id$="-name"]')).toBe(true);
    const cancel = button(t('shared-cancel'))!;
    cancel.focus();
    await click(cancel);
    expect(document.activeElement === button(action)).toBe(true);
  });

  it('does not focus the text field on a pointer click', async () => {
    await render(fake([]).source);
    act(() => { button('Add')!.dispatchEvent(new MouseEvent('click', { bubbles: true, detail: 1 })); });
    expect(host.querySelector('input[id$="-name"]')).toBeTruthy();
    expect(document.activeElement).not.toBe(host.querySelector('input[id$="-name"]'));
  });

  it.each([false, true])('returns to the saved row unless focus has moved (left=%s)', async left => {
    const f = fake([docs]);
    let finish!: (value: SharedResult) => void;
    f.source.publish = () => new Promise(resolve => { finish = resolve; });
    await render(f.source);
    await click(button('Change'));
    const submit = button('Sign and share the change')!;
    submit.focus();
    await click(submit);
    const other = document.createElement('button');
    host.append(other);
    if (left) other.focus();
    await act(async () => { finish({ ok: true }); });
    const row = host.querySelector('.set-item__name')!.closest('li');
    expect(document.activeElement === (left ? other : row)).toBe(true);
  });

  it('leaves a removed file on the next file, then Add files, never a Remove button', async () => {
    await startSkill(fake([]));
    await pickFiles([file('one.md', 'a'), file('two.md', 'b')]);
    for (const name of ['one.md', 'two.md']) {
      const remove = button(t('shared-skill-file-remove', { name }))!;
      remove.focus();
      await click(remove);
      const target = name === 'one.md' ? host.querySelector('[title="two.md"]')!.closest('li') : button(t('shared-skill-files-add'));
      expect(document.activeElement === target).toBe(true);
    }
  });
});
