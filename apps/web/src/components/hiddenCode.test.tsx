// @vitest-environment jsdom
// t-583 W001: a diff or a file read in the window must not read differently from what the code does. Direction-changing (bidi) and
// invisible characters in repository text are drawn as visible escapes (`visible()`), and the view says the file holds some.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { renderToStaticMarkup } from 'react-dom/server';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import { readDiff } from '../net/diff';
import { FileBody } from './ChangesView';
import { FilesView } from './FilesView';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
(globalThis as { ResizeObserver?: unknown }).ResizeObserver = class { observe() {} unobserve() {} disconnect() {} };

// "Trojan Source": the check reads `admin` but the right-to-left override makes the line look like a comment ends before it.
const TROJAN = 'if (access_level != "user‮ ⁦// Check if admin⁩ ⁦") {';
const diffOf = (line: string, head = '@@ -1,1 +1,1 @@') => `diff --git a/src/a.ts b/src/a.ts\n--- a/src/a.ts\n+++ b/src/a.ts\n${head}\n-old\n+${line}\n`;
const body = (diff: string) => {
  const file = readDiff({ diff })[0];
  return renderToStaticMarkup(<FileBody file={file as never} layout="unified" wrap={false} text={undefined} opened={new Set()} canExpand onOpenGap={() => {}}
    showAll={false} onShowAll={() => {}} single={undefined} onLoadSingle={() => {}} onRetryText={() => {}} />);
};
const BIDI = ['‮', '⁦', '⁩', '​'];

describe('hidden and direction-changing characters in a diff', () => {
  beforeEach(() => setLanguage('en'));

  it('draws them as escapes and says the file holds some', () => {
    const html = body(diffOf(TROJAN));
    expect(BIDI.some((c) => html.includes(c))).toBe(false);
    expect(html).toContain('\\u{202e}');
    expect(html).toContain('\\u{2066}');
    expect(html).toContain(t('code-hidden-characters'));
  });

  it('escapes them in a hunk header too (its context is code)', () => {
    const html = body(diffOf('new', '@@ -1,1 +1,1 @@ fn ok​()'));
    expect(html).not.toContain('​');
    expect(html).toContain('fn ok\\u{200b}()');
  });

  it('negative control: a plain diff shows its text and no notice', () => {
    const html = body(diffOf('let ok = "user";'));
    expect(html).toContain('let ok = &quot;user&quot;;');
    expect(html).not.toContain(t('code-hidden-characters'));
  });

  it('has the Turkish words', () => {
    setLanguage('tr');
    expect(t('code-hidden-characters')).toBe('Bu dosyada gizli ya da yön değiştiren karakterler var. Kod çalıştığı gibi okunsun diye kaçış kodları olarak gösteriliyorlar.');
  });
});

describe('hidden and direction-changing characters in a file', () => {
  let host: HTMLElement;
  let root: Root;
  beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.appendChild(host); root = createRoot(host); });
  afterEach(() => { act(() => root.unmount()); host.remove(); });

  const open = async (text: string) => {
    const files = { list: () => Promise.resolve([{ name: 'a.ts', isDir: false, size: text.length }]), read: () => Promise.resolve(new TextEncoder().encode(text)) };
    await act(async () => { root.render(<FilesView files={files} />); });
    await act(async () => { host.querySelector<HTMLElement>('[data-path="a.ts"]')!.click(); await Promise.resolve(); });
    return host.querySelector('[role=region]')?.parentElement?.textContent ?? '';
  };

  it('draws them as escapes and says the file holds some; the copy is the file as it is', async () => {
    const shown = await open(`${TROJAN}\n}\n`);
    expect(BIDI.some((c) => shown.includes(c))).toBe(false);
    expect(shown).toContain('\\u{202e}');
    expect(host.textContent).toContain(t('code-hidden-characters'));
    const writeText = vi.fn(() => Promise.resolve());
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
    await act(async () => { host.querySelector<HTMLButtonElement>(`button[aria-label="${t('files-copy')}"]`)!.click(); await Promise.resolve(); });
    expect(writeText).toHaveBeenCalledWith(`${TROJAN}\n}\n`);
  });

  it('negative control: a plain file has no notice', async () => {
    await open('let ok = 1;\n');
    expect(host.textContent).toContain('let ok = 1;');
    expect(host.textContent).not.toContain(t('code-hidden-characters'));
  });
});
