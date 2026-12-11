// @vitest-environment jsdom
// t-6188: the window's history of copies (memory only) and what looks like a secret in it.
import { afterEach, describe, expect, it, vi } from 'vitest';
import { createCopyHistory, MAX_COPIES } from './copyHistory';
import { looksSecret } from './secretText';
import { writeClipboardText } from './clipboard';
import { copyHistory } from './copyHistory';
import { registerClipboardTarget } from './clipboardTarget';

afterEach(() => {
  vi.unstubAllGlobals();
  copyHistory.setKeep(true);
  copyHistory.clear();
  document.body.replaceChildren();
});

describe('the history of copies', () => {
  it('keeps copies newest first, moves a repeated text to the top and stops at its bound', () => {
    let clock = 0;
    const history = createCopyHistory(() => ++clock);
    history.record('one', { source: 'claude · amber', machine: 'laptop' });
    history.record('two');
    history.record('one');
    expect(history.state().items.map((x) => x.text)).toEqual(['one', 'two']);
    expect(history.state().items[0]?.at).toBe(3);
    for (let i = 0; i < MAX_COPIES + 5; i++) history.record(`copy ${i}`);
    expect(history.state().items).toHaveLength(MAX_COPIES);
    expect(history.state().items[0]?.text).toBe(`copy ${MAX_COPIES + 4}`);
  });

  it('records nothing while history is off, and turning it off empties it', () => {
    const history = createCopyHistory();
    history.record('kept');
    history.setKeep(false);
    expect(history.state()).toEqual({ items: [], keep: false });
    history.record('not kept');
    expect(history.state().items).toEqual([]);
    history.setKeep(true);
    history.record('again');
    expect(history.state().items.map((x) => x.text)).toEqual(['again']);
  });

  it('removes one item or clears all, and tells its listeners', () => {
    const history = createCopyHistory();
    const seen = vi.fn();
    history.subscribe(seen);
    const recorded = vi.fn();
    history.onRecord(recorded);
    history.record('a');
    history.record('b');
    expect(recorded).toHaveBeenCalledTimes(2);
    history.remove(history.state().items[0]!.id);
    expect(history.state().items.map((x) => x.text)).toEqual(['a']);
    history.clear();
    expect(history.state().items).toEqual([]);
    expect(seen).toHaveBeenCalledTimes(4);
  });

  it('marks a copy that looks like a secret', () => {
    const history = createCopyHistory();
    history.record('export OPENAI_API_KEY=sk-proj-abcdefghijklmnopqrstuvwxyz012345');
    history.record('git status');
    expect(history.state().items.map((x) => x.secret)).toEqual([false, true]);
  });

  it('records a copy made through the window, with the pane it was made in, and not one taken from the history', async () => {
    vi.stubGlobal('navigator', { clipboard: { writeText: vi.fn(async () => {}) } });
    const pane = document.createElement('div');
    const field = document.createElement('textarea');
    pane.append(field);
    document.body.append(pane);
    registerClipboardTarget(pane, () => true, { label: 'claude · amber', machine: 'laptop', kind: 'terminal' });
    field.focus();
    await writeClipboardText('npm test');
    await writeClipboardText('from the list', { record: false });
    expect(copyHistory.state().items.map((x) => [x.text, x.source, x.machine])).toEqual([['npm test', 'claude · amber', 'laptop']]);
  });

  it('records nothing when the copy fails', async () => {
    vi.stubGlobal('navigator', {});
    Object.defineProperty(document, 'execCommand', { configurable: true, value: () => false });
    await expect(writeClipboardText('refused')).rejects.toThrow();
    expect(copyHistory.state().items).toEqual([]);
    Reflect.deleteProperty(document, 'execCommand');
  });
});

describe('what looks like a secret', () => {
  it.each([
    'sk-ant-api03-abcdefghijklmnopqrstuvwxyz',
    'ghp_abcdefghijklmnopqrstuvwxyz0123456789',
    'AKIAIOSFODNN7EXAMPLE',
    '-----BEGIN OPENSSH PRIVATE KEY-----\nb3BlbnNzaC1rZXktdjEAAAAA\n-----END OPENSSH PRIVATE KEY-----',
    'password = hunter2hunter2',
    'Authorization: Bearer abcdef123456789',
    'DB_PASSWORD="c0rrect-h0rse-battery"',
    'token Xy7kQ2pL9mN4vR8sT1wZ6bC3dF5gH0jK',
  ])('masks %s', (text) => expect(looksSecret(text)).toBe(true));
  it.each([
    'git status',
    'cargo test -p agora-node --lib',
    '1de132c7a5f0e6b9d4c3a2b1f0e9d8c7b6a5f4e3',
    'crates/agora-node/src/supervisor/restart.rs',
    'The tests passed on macOS and Linux.',
    'https://example.com/docs/getting-started',
  ])('shows %s', (text) => expect(looksSecret(text)).toBe(false));
});
