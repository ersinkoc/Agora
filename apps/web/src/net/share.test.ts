// ADR-0122: the window builds exactly the bytes the hub and the node check (the shared vectors), and signs a word a device's key
// verifies.
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { toHex } from './approval';
import { promptLaunch, contentBytes, itemHash, parseValues, publishErrorKey, refusalWords, sharedItemsOf, sharedSourceFor, shareSignedMessage, signShareWord, skillFileFrom, validSkillPath, type ShareItemDef } from './share';

type Vector = {
  name: string; action: 'publish' | 'remove'; item_name: string; project_id: string; kinds: string[]; issued_ms: number;
  content_hex: string; item_hash: string; hex: string;
  item: null | { name: string; kind: 'mcp_server' | 'skill'; mcp?: { command?: string; args?: string[]; env?: [string, string][]; url?: string; headers?: [string, string][] };
    skill?: { description: string; files: { path: string; content: string }[] } };
};

const doc = JSON.parse(readFileSync('../../schema/fixtures/signing/share-item-v1.json', 'utf8')) as { cases: Vector[] };

const itemOf = (v: NonNullable<Vector['item']>): ShareItemDef => (v.kind === 'mcp_server'
  ? { name: v.name, kind: 'mcp_server', mcp: {
    command: v.mcp?.command ?? '', args: v.mcp?.args ?? [], url: v.mcp?.url ?? '',
    env: (v.mcp?.env ?? []).map(([name, value]) => ({ name, value })), headers: (v.mcp?.headers ?? []).map(([name, value]) => ({ name, value })),
  } }
  : { name: v.name, kind: 'skill', skill: v.skill });

describe('shared items', () => {
  it('build the vectors byte for byte', async () => {
    expect(doc.cases.length).toBeGreaterThanOrEqual(4);
    for (const c of doc.cases) {
      if (c.item) {
        const item = itemOf(c.item);
        expect(toHex(await contentBytes(item)), c.name).toBe(c.content_hex);
        expect(await itemHash(item), c.name).toBe(c.item_hash);
      }
      expect(toHex(shareSignedMessage(c.action, c.item_name, c.item_hash, { projectId: c.project_id, kinds: c.kinds }, c.issued_ms)), c.name).toBe(c.hex);
    }
  });

  it('sign a word that the device key verifies', async () => {
    const pair = await crypto.subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, true, ['sign', 'verify']);
    const device = { id: 'web-1', keys: pair } as never;
    const item: ShareItemDef = { name: 'db', kind: 'mcp_server', mcp: { command: 'npx', args: ['-y'], env: [], url: '', headers: [] } };
    const w = await signShareWord(device, 'db', item, { projectId: '', kinds: [] }, 7);
    expect(w.itemHash).toBe(await itemHash(item));
    const message = shareSignedMessage('publish', 'db', w.itemHash as string, { projectId: '', kinds: [] }, 7);
    expect(await crypto.subtle.verify({ name: 'ECDSA', hash: 'SHA-256' }, pair.publicKey, w.signature as BufferSource, message as BufferSource)).toBe(true);
    const removal = await signShareWord(device, 'db', undefined, { projectId: '', kinds: [] }, 8);
    expect(removal.itemHash).toBe('');
    expect('item' in removal).toBe(false);
  });
});

describe('the shared items source', () => {
  it('reads the list the hub sends, content included, by name', () => {
    const items = sharedItemsOf({ items: [
      { name: 'zeta', kind: 1, itemHash: 'h2', issuedMs: 5, signerDeviceId: 'web-1', scope: { projectId: 'p', kinds: ['claude-code'] },
        signed: { item: { mcp: { url: 'https://z.example', headers: [{ name: 'A', value: '1' }] } } }, refused: [{ nodeId: 'n', code: 'share.refused', reason: 'older' }] },
      { name: 'alpha', kind: 1, itemHash: 'h1', issuedMs: '7', signed: { item: { mcp: { command: 'npx', args: ['-y'] } } } },
      { name: 'odd', kind: 9 },
    ] });
    expect(items.map((i) => i.name)).toEqual(['alpha', 'zeta']);
    expect(items[0]).toMatchObject({ issuedMs: 7, scope: { projectId: '', kinds: [] }, mcp: { command: 'npx', args: ['-y'], env: [] }, refused: [] });
    expect(items[1]).toMatchObject({ scope: { projectId: 'p', kinds: ['claude-code'] }, mcp: { url: 'https://z.example' }, refused: [{ node: 'n', reason: 'older' }] });
    expect(sharedItemsOf(undefined)).toEqual([]);
  });

  it('reads a skill with its description and files, bytes or base64 alike', () => {
    const [skill] = sharedItemsOf({ items: [{ name: 'review', kind: 2, signed: { item: { skill: { description: 'when reviewing', files: [
      { path: 'SKILL.md', content: new TextEncoder().encode('cite the file') }, { path: 'refs/a.md', content: btoa('short') }, { path: 'bad', content: new Uint8Array([0xff]) },
    ] } } } }] });
    expect(skill).toMatchObject({ kind: 'skill', mcp: undefined, skill: { description: 'when reviewing', files: [
      { path: 'SKILL.md', content: 'cite the file' }, { path: 'refs/a.md', content: 'short' }, { path: 'bad', content: '' },
    ] } });
  });

  it('signs a publish after the word it replaces, and a removal under the item\'s scope', async () => {
    const pair = await crypto.subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, true, ['sign', 'verify']);
    type Sent = { shareItemPublish: { signed: Record<string, unknown> }; shareItemRemove: { signed: Record<string, unknown> } };
    const sent: Sent[] = [];
    const source = sharedSourceFor(async (body) => { sent.push(body as Sent); return {}; }, { id: 'web-1', keys: pair } as never, () => 100);
    const item: ShareItemDef = { name: 'db', kind: 'mcp_server', mcp: { command: 'npx', args: [], env: [], url: '', headers: [] } };
    expect(await source.publish(item, { projectId: '', kinds: [] }, 500)).toEqual({ ok: true });
    expect(sent[0]?.shareItemPublish.signed).toMatchObject({ name: 'db', issuedMs: 501, signerDeviceId: 'web-1' });
    await source.remove({ name: 'db', kind: 'mcp_server', hash: 'x', issuedMs: 501, signer: 'web-1', scope: { projectId: 'p', kinds: [] }, refused: [] });
    expect(sent[1]?.shareItemRemove.signed).toMatchObject({ name: 'db', issuedMs: 502, itemHash: '', scope: { projectId: 'p' } });
    expect(sent[1]?.shareItemRemove.signed.item).toBeUndefined();
  });

  it('gives back the hub\'s refusal as its code and reason', async () => {
    const pair = await crypto.subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, true, ['sign', 'verify']);
    const source = sharedSourceFor(async () => { throw { code: 'share.refused', params: { reason: 'limit' } }; }, { id: 'w', keys: pair } as never);
    const r = await source.publish({ name: 'db', kind: 'mcp_server', mcp: { command: 'x', args: [], env: [], url: '', headers: [] } }, { projectId: '', kinds: [] });
    expect(r).toEqual({ ok: false, code: 'share.refused', reason: 'limit' });
    expect(publishErrorKey(r as { code: string; reason?: string })).toBe('shared-error-limit');
    expect(publishErrorKey({ code: 'approval.signature_invalid' })).toBe('shared-error-device');
    expect(publishErrorKey({ code: 'auth.forbidden' })).toBe('shared-error-owner');
  });

  it('names every reason a machine gives', () => {
    expect(refusalWords({ node: 'n', code: 'share.refused', reason: 'secret_needs_launcher' }).key).toBe('shared-refused-secret-needs-launcher');
    expect(refusalWords({ node: 'n', code: 'share.refused', reason: 'secret_url_not_allowed' }).key).toBe('shared-refused-secret-url-not-allowed');
    expect(refusalWords({ node: 'n', code: 'share.refused', reason: 'bridge_unavailable' }).key).toBe('shared-refused-bridge-unavailable');
    expect(refusalWords({ node: 'n', code: 'share.refused', reason: 'skill_header' }).key).toBe('shared-refused-skill-header');
    expect(refusalWords({ node: 'n', code: 'share.refused', reason: 'skill_not_written' }).key).toBe('shared-refused-skill-not-written');
    expect(refusalWords({ node: 'n', code: 'share.refused', reason: 'skill_policy_file' }).key).toBe('shared-refused-skill-policy-file');
    expect(refusalWords({ node: 'n', code: 'share.refused', reason: 'skills_not_loaded' }).key).toBe('shared-refused-skills-not-loaded');
    expect(refusalWords({ node: 'n', code: 'share.refused', reason: 'reserved_name' }).key).toBe('shared-refused-reserved-name');
    expect(refusalWords({ node: 'n', code: 'approval.signature_invalid', reason: 'signature' }).key).toBe('shared-refused-signer-untrusted');
    expect(refusalWords({ node: 'n', code: 'share.secret_missing', reason: 'DOCS' })).toEqual({ key: 'shared-refused-secret', args: { secret: 'DOCS' } });
    expect(refusalWords({ node: 'n', code: 'share.secret_missing', reason: `A\u202eB${'x'.repeat(100)}` }).args?.secret).toBe(`A\\u{202e}B${'x'.repeat(100)}`.slice(0, 64));
    expect(refusalWords({ node: 'n', code: 'share.refused', reason: 'something_new' }).key).toBe('shared-refused-other');
  });

  it('reads environment and header lines', () => {
    expect(parseValues('A=1\n\n B = two words ', '=')).toEqual([{ name: 'A', value: '1' }, { name: 'B', value: 'two words' }]);
    expect(parseValues('Authorization: Bearer x:y', ':')).toEqual([{ name: 'Authorization', value: 'Bearer x:y' }]);
    expect(parseValues('=1', '=')).toBeUndefined();
    expect(parseValues('A=1\nA=2', '=')).toBeUndefined();
  });
});

// t-6780: the same rules for a file beside SKILL.md as `agora_protocol::share` (valid_skill_path, portable_part, check_item_shown).
describe('a skill file from the person\'s disk', () => {
  const bytes = (t: string) => new TextEncoder().encode(t);
  it('keeps a path of letters, digits and . _ -, one part or several, and refuses the rest as the hub does', () => {
    for (const ok of ['notes.md', 'a/b/c.txt', 'v1.2_final-draft.md', '.hidden']) expect(validSkillPath(ok), ok).toBe(true);
    for (const bad of ['', '/abs', 'a//b', 'a/./b', '../up', 'a/..', 'sp ace.md', 'ü.md', 'tab\t.md', 'x'.repeat(256), 'end.', 'dir./f', 'CON', 'con.txt', 'Nul.md', 'COM3.log', 'lpt0', 'a/aux/b']) expect(validSkillPath(bad), bad).toBe(false);
    expect(validSkillPath('x'.repeat(255))).toBe(true);
    expect(validSkillPath('console.md')).toBe(true);
    expect(validSkillPath('com10.md')).toBe(true);
  });
  it('is UTF-8 text with line ends as \\n and nothing that does not show', () => {
    expect(skillFileFrom('a.md', bytes('one\r\ntwo\rthree\n\ttab'))).toEqual({ ok: true, file: { path: 'a.md', content: 'one\ntwo\nthree\n\ttab' } });
    expect(skillFileFrom('a.md', new Uint8Array([0xc3, 0x28]))).toEqual({ ok: false, why: 'text' });
    expect(skillFileFrom('a.md', bytes('x\u0000y'))).toEqual({ ok: false, why: 'hidden' });
    expect(skillFileFrom('a.md', bytes('x\u202ey'))).toEqual({ ok: false, why: 'hidden' });
    expect(skillFileFrom('a.md', bytes('x\u200by'))).toEqual({ ok: false, why: 'hidden' });
  });
  it('is never SKILL.md, in any case, which the form writes itself, and never a name that does not pass', () => {
    expect(skillFileFrom('SKILL.md', bytes('x'))).toEqual({ ok: false, why: 'main' });
    expect(skillFileFrom('skill.MD', bytes('x'))).toEqual({ ok: false, why: 'main' });
    expect(skillFileFrom('nul.txt', bytes('x'))).toEqual({ ok: false, why: 'name' });
    expect(skillFileFrom('a\u202eb.md', bytes('x'))).toEqual({ ok: false, why: 'name' });
  });
});

describe('the scope a word signs', () => {
  it('holds the kinds: the same item for other kinds is another word, and the order of the kinds is part of it', () => {
    const at = (kinds: string[]) => toHex(shareSignedMessage('publish', 'db', 'ab'.repeat(32), { projectId: '', kinds }, 5));
    expect(at([])).not.toBe(at(['codex']));
    expect(at(['codex'])).not.toBe(at(['claude-code']));
    expect(at(['codex'])).toBe(at(['codex']));
  });
});

it('signs the prompt domain, description and exact text and reads it back', async () => {
  const item: ShareItemDef = { kind: 'system_prompt', name: 'parser', systemPrompt: {description: 'Review', text: 'Review syntax.\nReport issues.'} };
  const expected = 'agora-share-item-content-v1\0' + '13:system_prompt6:parser6:Review29:Review syntax.\nReport issues.';
  expect(new TextDecoder().decode(await contentBytes(item))).toBe(expected);
  const items = sharedItemsOf({items: [{ name: item.name, kind: 3, signed: {item} }]});
  expect(items[0]?.systemPrompt).toEqual(item.systemPrompt);
});

it('a private prompt edit cannot authorize publication to the shared library', async () => {
  const keys = await crypto.subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, true, ['sign', 'verify']);
  const content = { name: 'review', kind: 'system_prompt', systemPrompt: { description: 'Check', text: 'Read' } } as const;
  const item = { ...content, scope: { projectId: '', kinds: [] }, hash: await itemHash(content), signer: 'owner', issuedMs: 1, refused: [] };
  const { prompt } = await promptLaunch({ id: 'owner', keys } as never, { item, edit: 'Private' }, 'p', 'cli', [], [], [], '', false);
  const scope = { projectId: 'p', kinds: ['cli'] };
  expect(prompt.scope).toEqual(scope);
  const publicBytes = shareSignedMessage('publish', item.name, String(prompt.itemHash), scope, Number(prompt.issuedMs));
  const verify = (bytes: Uint8Array) => crypto.subtle.verify({ name: 'ECDSA', hash: 'SHA-256' },
    keys.publicKey, prompt.signature as BufferSource, bytes as BufferSource);
  expect(await verify(publicBytes)).toBe(false);
  expect(await verify(Uint8Array.from([...new TextEncoder().encode('private-prompt-v1\0'), ...publicBytes]))).toBe(true);
});

it('accepts system_prompt scoped to a projectId differing by case or .git suffix', async () => {
  const keys = await crypto.subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, true, ['sign', 'verify']);
  const content = { name: 'prompt-a', kind: 'system_prompt', systemPrompt: { description: 'Desc', text: 'Be helpful' } } as const;
  const item = { ...content, scope: { projectId: 'github.com/org/repo#1', kinds: [] }, hash: await itemHash(content), signer: 'owner', issuedMs: 1, refused: [] };
  const { prompt } = await promptLaunch({ id: 'owner', keys } as never, { item }, 'github.com/Org/Repo.git#1', 'claude-code', [], [], [], '', false);
  expect(prompt.name).toBe('prompt-a');
});
