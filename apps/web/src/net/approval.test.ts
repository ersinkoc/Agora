import { readFileSync } from 'node:fs';
import { describe, expect, it, vi } from 'vitest';
import { ROLE_REFUSAL } from './startRefusal';
import { t } from '../i18n';
import { approvalFailureKey, indexedDbStore, isUntrustedRefusal, signApproval, signedMessage, thisDevice, newDevice, toHex, type KeyStore } from './approval';

function memoryStore(): KeyStore {
  let saved: Awaited<ReturnType<KeyStore['load']>>;
  return { load: async () => saved, save: async (d) => { saved = d; } };
}

describe('device storage', () => {
  it('closes on a synchronous transaction failure and an asynchronous write failure', async () => {
    const failure = new DOMException('Write failed', 'AbortError');
    const write = { error: failure, onerror: () => {} };
    const db = { close: vi.fn(), transaction: vi.fn()
      .mockImplementationOnce(() => { throw failure; })
      .mockReturnValue({ objectStore: () => ({ put: () => write }) }) };
    const open = { result: db, onsuccess: () => {} };
    vi.stubGlobal('indexedDB', { open: () => open });
    try {
      const store = indexedDbStore()!;
      const load = store.load();
      open.onsuccess();
      await expect(load).rejects.toBe(failure);
      expect(db.close).toHaveBeenCalledTimes(1);
      const save = store.save(await thisDevice(memoryStore()));
      open.onsuccess();
      await Promise.resolve();
      expect(db.close).toHaveBeenCalledTimes(1);
      write.onerror();
      await expect(save).rejects.toBe(failure);
      expect(db.close).toHaveBeenCalledTimes(2);
    } finally { vi.unstubAllGlobals(); }
  });

  it('rejects a failed WebKit result read without replacing the device and allows a later read', async () => {
    const failure = new DOMException('Cannot clone', 'DataCloneError');
    const saved = await thisDevice(memoryStore());
    let unreadable = true;
    const read = {
      onsuccess: () => {},
      get result() { if (unreadable) throw failure; return saved; },
    };
    const put = vi.fn();
    const db = { close: vi.fn(), transaction: () => ({ objectStore: () => ({ get: () => read, put }) }) };
    const open = { result: db, onsuccess: () => {} };
    vi.stubGlobal('indexedDB', { open: () => open });
    try {
      const store = indexedDbStore()!;
      const load = async () => {
        const pending = thisDevice(store);
        open.onsuccess();
        await Promise.resolve();
        expect(() => read.onsuccess()).not.toThrow();
        return pending;
      };
      await expect(load()).rejects.toBe(failure);
      expect(db.close).toHaveBeenCalledTimes(1);
      unreadable = false;
      expect((await load()).id).toBe(saved.id);
      expect(put).not.toHaveBeenCalled();
      expect(db.close).toHaveBeenCalledTimes(2);
    } finally { vi.unstubAllGlobals(); }
  });
});

describe('approval signatures', () => {
  it('signs exactly the bytes the node rebuilds', () => {
    // b"agora-approval-v1" NUL "node-1" NUL "ap-1" NUL 1  (crates/agora-node/src/approvals.rs)
    const want = [...new TextEncoder().encode('agora-approval-v1'), 0, ...new TextEncoder().encode('node-1'), 0, ...new TextEncoder().encode('ap-1'), 0, 1];
    expect(Array.from(signedMessage('node-1', 'ap-1', true))).toEqual(want);
    expect(signedMessage('node-1', 'ap-1', false).at(-1)).toBe(0);
  });

  it('keeps one device key, whose raw signature verifies against its public key', async () => {
    const store = memoryStore();
    const d = await thisDevice(store);
    expect(d.id).toMatch(/^web-[0-9a-f]{16}$/); // 64 random bits
    expect(d.publicKeyHex).toHaveLength(130); // 65 bytes
    expect(d.publicKeyHex.startsWith('04')).toBe(true);
    expect((await thisDevice(store)).publicKeyHex).toBe(d.publicKeyHex); // second visit: same key

    const sig = await signApproval(d, 'node-1', 'ap-1', true);
    expect(sig).toHaveLength(64); // r || s, what the node verifies
    const ok = await crypto.subtle.verify({ name: 'ECDSA', hash: 'SHA-256' }, d.keys.publicKey, sig as BufferSource, signedMessage('node-1', 'ap-1', true) as BufferSource);
    expect(ok).toBe(true);
    const flipped = await crypto.subtle.verify({ name: 'ECDSA', hash: 'SHA-256' }, d.keys.publicKey, sig as BufferSource, signedMessage('node-1', 'ap-1', false) as BufferSource);
    expect(flipped).toBe(false);
    expect(toHex(new Uint8Array([1, 255]))).toBe('01ff');
  });

  it('never exposes the private key bytes', async () => {
    const d = await thisDevice(memoryStore());
    await expect(crypto.subtle.exportKey('pkcs8', d.keys.privateKey)).rejects.toBeTruthy();
  });
});

describe('why an answer did not go through', () => {
  it('says a refusal for another project is lasting and never asks to try again', () => {
    expect(approvalFailureKey('auth.forbidden')).toBe('approval-forbidden');
    expect(approvalFailureKey('approval.signature_invalid')).toBe('approval-not-trusted');
    expect(isUntrustedRefusal('approval.signature_invalid')).toBe(true);
    expect(isUntrustedRefusal('approval.signature_invalid', true)).toBe(false);
    expect(isUntrustedRefusal('auth.forbidden')).toBe(false);
    expect(approvalFailureKey('hub.unreachable')).toBe('approval-failed');
    expect(approvalFailureKey(undefined)).toBe('approval-failed');
  });
  it('says to wait and try again when the agent did not take the answer in time, and to start it again when it stopped (ADR-0110)', () => {
    expect(approvalFailureKey('adapter.no_answer')).toBe('approval-no-answer');
    expect(approvalFailureKey('adapter.agent_exited')).toBe('approval-agent-exited');
    for (const lang of ['en', 'tr']) {
      const src = readFileSync(`../../locales/${lang}/web.ftl`, 'utf8');
      for (const k of ['approval-no-answer', 'approval-agent-exited']) expect(src).toMatch(new RegExp(`^${k} = `, 'm'));
    }
  });
  it('says the person\'s role when the hub refused the answer for it, not this device (#1044)', () => {
    expect(approvalFailureKey(ROLE_REFUSAL)).toBe('approval-role');
    expect(t('approval-role')).toContain('Your role');
    expect(t('approval-role')).not.toContain('device');
  });
});

describe('a removed browser starts again (audit F493)', () => {
  it('makes and saves a new key and id, which the next visit reads back', async () => {
    const store = memoryStore();
    const first = await thisDevice(store);
    const fresh = await newDevice(store);
    expect(fresh.id).not.toBe(first.id);
    expect(fresh.id).toMatch(/^web-[0-9a-f]{16}$/);
    expect(fresh.publicKeyHex).not.toBe(first.publicKeyHex);
    const again = await thisDevice(store);
    expect(again.publicKeyHex).toBe(fresh.publicKeyHex);
    expect(again.id).toBe(fresh.id);
  });

  it('keeps the new device when an in-flight thisDevice was suspended before save (F517121)', async () => {
    let saved: Awaited<ReturnType<KeyStore['load']>>;
    let releaseLoad!: (v: Awaited<ReturnType<KeyStore['load']>>) => void;
    let firstLoad = true;
    const store: KeyStore = {
      load: () => {
        if (firstLoad) {
          firstLoad = false;
          return new Promise((r) => { releaseLoad = r; });
        }
        return Promise.resolve(saved);
      },
      save: async (d) => { saved = d; },
    };
    const pending = thisDevice(store);
    const fresh = await newDevice(store);
    releaseLoad(undefined);
    const settled = await pending;
    expect(settled.id).toBe(fresh.id);
    expect((await thisDevice(store)).id).toBe(fresh.id);
  });
});
