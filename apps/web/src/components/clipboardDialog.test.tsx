// @vitest-environment jsdom
import { webcrypto } from 'node:crypto';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeAll, beforeEach, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import { toHex } from '../net/approval';
import { generateClipboardDeviceKey, openClipboardPreview, type ClipboardDeviceKey } from '../net/clipboardCrypto';
import type { clipboardTransport } from '../net/clipboardTransport';
import { ClipboardDialog } from './ClipboardDialog';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let key: ClipboardDeviceKey;
vi.mock('../net/clipboardDevice', () => ({
  readClipboardDeviceKey: async () => key,
  clipboardPin: async () => undefined,
}));

let host: HTMLDivElement;
let root: Root;
const deviceId = 'web-fixture';
const draft = { text: 'one fixture line\nand another', source: { agent: 'Fixture agent' } };
type Operation = Parameters<ReturnType<typeof clipboardTransport>>[0];

beforeAll(async () => {
  vi.stubGlobal('crypto', webcrypto);
  key = await generateClipboardDeviceKey();
  vi.unstubAllGlobals();
}, 15_000);
beforeEach(() => {
  vi.stubGlobal('crypto', webcrypto);
  setLanguage('en');
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  vi.unstubAllGlobals();
});

const button = (label: string) => [...document.querySelectorAll('button')].find((item) => item.textContent === t(label));
const present = (revise?: () => number) => {
  const send = vi.fn(async (operation: Operation) => {
    if (operation.devices) return { devices: {
      devices: [{ deviceId, enrolled: true, encryptionPublicKey: key.publicKeySpki }],
      membershipRevision: revise?.() ?? 8,
    } };
    if (operation.list) return { list: { items: [], clearGeneration: 12 } };
    if (operation.put) return { put: { itemId: operation.put.itemId } };
    throw new Error('unexpected clipboard command');
  });
  const put = () => send.mock.calls.map(([operation]) => operation.put).find((value) => value !== undefined);
  const close = vi.fn(() => root.render(null));
  act(() => root.render(<ClipboardDialog deviceId={deviceId} send={send} initialDraft={draft}
    denied={false} onRefused={() => {}} onEnrollment={() => {}} close={close} />));
  return { send, put, close };
};
const ready = () => vi.waitFor(async () => {
  await act(async () => {});
  expect(button('clipboard-window-add')).toBeDefined();
});

it('stages read-only text without a put, then keeps its source inside the confirmed encrypted preview', async () => {
  const { put, send, close } = present();
  await ready();
  expect(document.querySelector('textarea')?.value).toBe(draft.text);
  expect(document.querySelector('textarea')?.readOnly).toBe(true);
  expect(document.body.textContent).toContain('From Fixture agent');
  expect(button('clipboard-window-read')).toBeUndefined();
  expect(put()).toBeUndefined();

  await act(async () => {
    button('clipboard-window-add')!.click();
    await vi.waitFor(() => expect(put()).toBeDefined());
  });
  const request = put()!;
  expect(send.mock.calls.filter(([operation]) => !!operation.devices)).toHaveLength(2);
  expect(request.expectedMembershipRevision).toBe(8);
  expect(request.expectedClearGeneration).toBe(12);
  await expect(openClipboardPreview(toHex(request.itemId!), { deviceId, privateKey: key.privateKey }, {
    iv: request.sealedPreview!.slice(0, 12), ciphertext: request.sealedPreview!.slice(12),
  }, request.recipients![0]!.sealedKey!)).resolves.toEqual(draft);
  act(() => button('clipboard-window-close')!.click());
  expect(close).toHaveBeenCalledWith(true);
});

it('refuses to send when enrollment changes after the review was opened', async () => {
  let revision = 8;
  const { put, send } = present(() => revision);
  await ready();
  revision++;
  await act(async () => {
    button('clipboard-window-add')!.click();
    await vi.waitFor(() => expect(send.mock.calls.filter(([operation]) => !!operation.devices)).toHaveLength(2));
  });
  expect(put()).toBeUndefined();
  expect(document.body.textContent).toContain(t('clipboard-window-error'));
});

it('refreshes the tab after an explicit refresh', async () => {
  const { close } = present();
  await ready();
  await act(async () => { button('clipboard-window-refresh')!.click(); });
  act(() => button('clipboard-window-close')!.click());
  expect(close).toHaveBeenCalledWith(true);
});

it('asks the person to wait after a rate limit and refreshes the tab on close', async () => {
  const { send, close } = present();
  await ready();
  send.mockRejectedValueOnce({ code: 'rate.limited' });
  await act(async () => { button('clipboard-window-refresh')!.click(); });
  expect(document.body.textContent).toContain(t('clipboard-window-rate-limited'));
  expect(document.body.textContent).not.toContain(t('clipboard-window-error'));
  act(() => button('clipboard-window-close')!.click());
  expect(close).toHaveBeenCalledWith(true);
});

it('closing the reviewed text never sends it', async () => {
  const { put, close } = present();
  await ready();
  act(() => button('clipboard-window-close')!.click());
  expect(close).toHaveBeenCalledWith(false);
  expect(put()).toBeUndefined();
});

it('resets busy and inFlight when send changes while an action is in flight (F517006)', async () => {
  let rejectPut!: (e: unknown) => void;
  const makeSend = (onPut: () => Promise<unknown>) => vi.fn(async (operation: Operation) => {
    if (operation.devices) {
      return { devices: { devices: [{ deviceId, enrolled: true, encryptionPublicKey: key.publicKeySpki }], membershipRevision: 8 } };
    }
    if (operation.list) return { list: { items: [], clearGeneration: 12 } };
    if (operation.put) { await onPut(); return { put: { itemId: operation.put.itemId } }; }
    throw new Error('unexpected clipboard command');
  });
  const staleSend = makeSend(() => new Promise((_, rej) => { rejectPut = rej; }));
  const freshSend = makeSend(async () => {});
  const close = vi.fn(() => root.render(null));

  act(() => root.render(<ClipboardDialog deviceId={deviceId} send={staleSend} initialDraft={draft}
    denied={false} onRefused={() => {}} onEnrollment={() => {}} close={close} />));
  await ready();
  await act(async () => { button('clipboard-window-add')!.click(); });
  await vi.waitFor(() => {
    expect(button('clipboard-window-add')!.disabled).toBe(true);
    expect(typeof rejectPut).toBe('function');
  });

  act(() => root.render(<ClipboardDialog deviceId={deviceId} send={freshSend} initialDraft={draft}
    denied={false} onRefused={() => {}} onEnrollment={() => {}} close={close} />));
  await ready();
  expect(button('clipboard-window-add')!.disabled).toBe(false);

  await act(async () => { rejectPut(new Error('stale')); });
  expect(document.body.textContent).not.toContain(t('clipboard-window-error'));
});
