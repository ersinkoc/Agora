// t-6188 step 4: the Clipboard tab's shared part (ADR-0164). Copies made in this window go, sealed, to the person's other enrolled devices,
// and theirs are listed here. "Send my copies to my other devices" is on by default once this device is enrolled (the maintainer,
// 2026-12-11; ADR-0164 decision 3's amendment), and stays a setting of this device. A secret-looking copy is never sent on its own: only
// the row's own Send sends it. A copy is sent only when every enrolled device's key is one this device checked (the dialog's matching
// step), to the device set the hub listed for it: a put against a changed set is refused at the hub.
// The hub keeps an item 15 minutes, in memory only, and sees neither its text nor its preview.
import type { agora } from '../gen/agora.js';
import { toHex } from './approval';
import { openClipboardBody, openClipboardPreview, sealClipboardItem, type ClipboardSealedPart, type ClipboardSource } from './clipboardCrypto';
import { clipboardPin, readClipboardDeviceKey, type StoredClipboardDeviceKey } from './clipboardDevice';
import type { clipboardTransport } from './clipboardTransport';
import { copyHistory as windowHistory, type CopyHistory, type CopyItem } from './copyHistory';
import { browserName, deviceLabel } from './devices';
import { hubNow } from './hubClock';
import { fitsClipboardText } from '../components/clipboardShare';

type Transport = ReturnType<typeof clipboardTransport>;
type Directory = agora.v1.IClipboardDevicesResult;

export function fromEnvelope(bytes?: Uint8Array | null): ClipboardSealedPart {
  if (!bytes || bytes.length < 28) throw new TypeError('clipboard envelope');
  return { iv: bytes.slice(0, 12), ciphertext: bytes.slice(12) };
}

export function envelope(part: ClipboardSealedPart): Uint8Array {
  const bytes = new Uint8Array(part.iv.length + part.ciphertext.length);
  bytes.set(part.iv);
  bytes.set(part.ciphertext, part.iv.length);
  return bytes;
}

export async function keyFingerprint(key: Uint8Array): Promise<string> {
  return toHex(new Uint8Array(await crypto.subtle.digest('SHA-256', new Uint8Array(key)))).slice(0, 24);
}

export function recipientsOf(directory: Directory) {
  return (directory.devices ?? []).flatMap((device) => device.enrolled && device.deviceId && device.encryptionPublicKey
    ? [{ deviceId: device.deviceId, publicKeySpki: device.encryptionPublicKey }] : []);
}

/**
 * - `off`: no shared clipboard here (no hub, locked, not offered, not a secure page): the tab says nothing about it.
 * - `setup`: this device has not asked to join it. `waiting`: it asked; another device lets it in.
 * - `check`: a device's key is not checked here yet, so nothing is sent. `ready`. `failed`: the hub did not answer.
 */
export type SharedStatus = 'off' | 'setup' | 'waiting' | 'check' | 'ready' | 'failed';

export interface SharedEntry {
  /** The item id, hex. */
  readonly id: string;
  readonly at: number;
  readonly expires: number;
  /** The sealed preview's text: the start of the copy. */
  readonly preview: string;
  readonly source?: ClipboardSource;
}

export interface SharedState {
  readonly status: SharedStatus;
  /** Items from the person's other devices, newest first. */
  readonly entries: readonly SharedEntry[];
  /** "Send my copies to my other devices". */
  readonly send: boolean;
  /** The texts of this window's copies that went to the other devices. */
  readonly sent: ReadonlySet<string>;
  /** ADR-0164 Amendment B: the hub takes a removed item off every device (`clipboard.remove.v1`); else Remove hides it here only. */
  readonly removes?: boolean;
}

export type SendResult = 'sent' | 'not-ready' | 'too-large' | 'failed';

const SEND_KEY = 'agora.clipboard.send';

export interface SharedClipboardDeps {
  readKey?: (deviceId: string) => Promise<StoredClipboardDeviceKey | undefined>;
  pin?: (deviceId: string, peer: string) => Promise<string | undefined>;
  now?: () => number;
  storage?: Pick<Storage, 'getItem' | 'setItem' | 'removeItem'>;
  history?: CopyHistory;
  /** How this device names itself on the items it sends (ADR-0164 Amendment B); the browser and system by default. */
  name?: () => string;
}

function storageOf(): Pick<Storage, 'getItem' | 'setItem' | 'removeItem'> | undefined {
  try { return typeof localStorage === 'undefined' ? undefined : localStorage; } catch { return undefined; }
}

export function createSharedClipboard(deps: SharedClipboardDeps = {}) {
  const readKey = deps.readKey ?? readClipboardDeviceKey;
  const pinOf = deps.pin ?? ((deviceId: string, peer: string) => clipboardPin(deviceId, peer));
  const now = deps.now ?? hubNow;
  const storage = deps.storage ?? storageOf();
  const history = deps.history ?? windowHistory;
  const nameOf = deps.name ?? browserName;
  const sendStored = () => { try { return storage?.getItem(SEND_KEY) !== 'off'; } catch { return true; } };

  let state: SharedState = { status: 'off', entries: [], send: sendStored(), sent: new Set(), removes: false };
  const listeners = new Set<() => void>();
  const set = (patch: Partial<SharedState>) => { state = { ...state, ...patch }; for (const listener of [...listeners]) listener(); };

  // What the current owner (one signed-in, unlocked window on one device) has learnt. A new owner starts over.
  let owner: Transport | undefined;
  let deviceId: string | undefined;
  let opener: (() => void) | undefined;
  let key: StoredClipboardDeviceKey | undefined;
  let directory: Directory | undefined;
  let clearGeneration: agora.v1.IClipboardListResult['clearGeneration'];
  let generation = 0;
  let refreshing: Promise<void> | undefined;
  // Item ids this window put, so its own copies are not listed back as another device's; the text sent under each still-listed id.
  const mine = new Map<string, string>();
  const hidden = new Set<string>();

  const current = (turn: number) => turn === generation;

  /** The device set as the hub has it now: whether every enrolled key is one this device checked, or undefined when not enrolled. */
  async function loadDirectory(turn: number): Promise<boolean | undefined> {
    if (!owner || !deviceId) return undefined;
    if (!key) {
      key = await readKey(deviceId);
      if (!current(turn)) return undefined;
      if (!key) { set({ status: 'setup', entries: [] }); return undefined; }
    }
    const response = (await owner({ devices: {} }))?.devices;
    if (!current(turn)) return undefined;
    if (!response) throw new TypeError('clipboard directory');
    const me = response.devices?.find((device) => device.deviceId === deviceId);
    if (!me?.encryptionPublicKey || toHex(me.encryptionPublicKey) !== toHex(key.publicKeySpki)) { set({ status: 'setup', entries: [] }); return undefined; }
    if (!me.enrolled) { set({ status: 'waiting', entries: [] }); return undefined; }
    const checks = await Promise.all((response.devices ?? []).map(async (device) => {
      if (!device.enrolled || device.deviceId === deviceId) return true;
      if (!device.deviceId || !device.encryptionPublicKey) return false;
      return await pinOf(deviceId!, device.deviceId) === await keyFingerprint(device.encryptionPublicKey);
    }));
    if (!current(turn)) return undefined;
    directory = response;
    return checks.every(Boolean);
  }

  async function loadEntries(turn: number, checked: boolean) {
    if (!owner || !deviceId || !key) return;
    const response = (await owner({ list: {} }))?.list;
    if (!current(turn)) return;
    if (!response) throw new TypeError('clipboard list');
    clearGeneration = response.clearGeneration;
    const reader = { deviceId, privateKey: key.privateKey };
    const listed = new Set<string>();
    const entries = (await Promise.all((response.items ?? []).map(async (item): Promise<SharedEntry | undefined> => {
      if (!item.itemId || !item.sealedKey) return undefined;
      const id = toHex(item.itemId);
      listed.add(id);
      if (mine.has(id) || hidden.has(id)) return undefined;
      try {
        const preview = await openClipboardPreview(id, reader, fromEnvelope(item.sealedPreview), item.sealedKey);
        return { id, at: Number(item.createdAtMs), expires: Number(item.expiresAtMs), preview: preview.text, source: preview.source };
      } catch { return undefined; }
    }))).filter((entry): entry is SharedEntry => entry !== undefined && entry.expires > now()).sort((a, b) => b.at - a.at);
    if (!current(turn)) return;
    // A text that left this window and expired (or was cleared) may be sent again.
    for (const id of [...mine.keys()]) if (!listed.has(id)) mine.delete(id);
    set({ status: checked ? 'ready' : 'check', entries, sent: new Set(mine.values()) });
  }

  /** Asks the hub again: who is enrolled, and what the other devices sent. One at a time. */
  function refresh(): Promise<void> {
    if (!owner) return Promise.resolve();
    if (refreshing) return refreshing;
    const turn = generation;
    refreshing = (async () => {
      try {
        const checked = await loadDirectory(turn);
        if (checked !== undefined && current(turn)) await loadEntries(turn, checked);
      } catch {
        if (current(turn)) set({ status: 'failed' });
      } finally {
        if (current(turn)) refreshing = undefined;
      }
    })();
    return refreshing;
  }

  async function share(text: string, item?: Pick<CopyItem, 'source' | 'machine'>): Promise<SendResult> {
    if (!fitsClipboardText(text)) return 'too-large';
    const turn = generation;
    if (!owner || !deviceId || !key || !directory || state.status !== 'ready') return 'not-ready';
    try {
      // The device set and its keys as the hub has them now: the put is checked against this revision.
      const checked = await loadDirectory(turn);
      if (!current(turn) || checked === undefined || !directory) return 'not-ready';
      if (!checked) { set({ status: 'check' }); return 'not-ready'; }
      const itemId = crypto.getRandomValues(new Uint8Array(16));
      const id = toHex(itemId);
      // ADR-0164 Amendment B: the device it came from travels sealed in the preview, so a receiving window names it after a reload too.
      const source: { device?: string; machine?: string; agent?: string } = { device: deviceLabel(nameOf(), deviceId) };
      if (item?.machine) source.machine = item.machine;
      if (item?.source) source.agent = item.source;
      const sealed = await sealClipboardItem(id, { text, source }, recipientsOf(directory));
      if (!current(turn) || !owner) return 'not-ready';
      await owner({ put: {
        itemId, expectedMembershipRevision: directory.membershipRevision, expectedClearGeneration: clearGeneration,
        sealedPreview: envelope(sealed.preview), sealedBody: envelope(sealed.body),
        recipients: sealed.wraps.map((wrap) => ({ deviceId: wrap.deviceId, sealedKey: wrap.wrappedKey })),
      } });
      if (!current(turn)) return 'not-ready';
      mine.set(id, text);
      set({ sent: new Set(mine.values()) });
      return 'sent';
    } catch {
      if (current(turn)) void refresh();
      return 'failed';
    }
  }

  // A copy made in this window goes on its own when sending is on, unless it looks secret or came from the shared clipboard itself.
  history.onRecord((item) => {
    if (!state.send || state.status !== 'ready' || item.secret || item.shared || state.sent.has(item.text)) return;
    void share(item.text, item);
  });

  return {
    subscribe(listener: () => void): () => void { listeners.add(listener); return () => { listeners.delete(listener); }; },
    state: (): SharedState => state,
    /**
     * The window's shared clipboard, or none: a sign-out, a lock, a lost link or another device starts over (nothing of the previous one
     * is kept). `open` shows the shared clipboard's own window, where this device joins and checks the others.
     */
    attach(transport: Transport | undefined, device: string | undefined, open?: () => void, removes = false): void {
      opener = open;
      if (removes !== state.removes) set({ removes });
      if (transport === owner && device === deviceId) return;
      generation++;
      owner = transport && device ? transport : undefined;
      deviceId = owner ? device : undefined;
      key = undefined;
      directory = undefined;
      clearGeneration = undefined;
      refreshing = undefined;
      mine.clear();
      hidden.clear();
      set({ status: 'off', entries: [], sent: new Set() });
      if (owner) void refresh();
    },
    refresh,
    async dialogClosed(refreshTab: boolean) {
      // Another device may have approved us while this tab was closed.
      if (refreshTab || state.status !== 'ready') await refresh();
    },
    /** Sends one copy, also a secret-looking one: the person asked for this one. */
    share,
    setSend(send: boolean): void {
      try { if (send) storage?.removeItem(SEND_KEY); else storage?.setItem(SEND_KEY, 'off'); } catch { /* this window only */ }
      set({ send });
    },
    /** Opens one item: its whole text, sealed to this device. */
    async take(entry: SharedEntry): Promise<string | undefined> {
      const turn = generation;
      if (!owner || !deviceId || !key) return undefined;
      try {
        const bytes = hexBytes(entry.id);
        const response = (await owner({ take: { itemId: bytes } }))?.take;
        if (!current(turn) || !response?.sealedKey || !response.itemId || toHex(response.itemId) !== entry.id) return undefined;
        return await openClipboardBody(entry.id, { deviceId, privateKey: key.privateKey }, fromEnvelope(response.sealedBody), response.sealedKey);
      } catch {
        return undefined;
      }
    },
    /**
     * Remove: off this window's list at once; where the hub offers it (ADR-0164 Amendment B), off every device's too. A hub without it, or
     * a remove that fails, leaves the item hidden in this window only (the hub keeps it until it expires or is cleared).
     */
    hide(id: string): void {
      hidden.add(id);
      set({ entries: state.entries.filter((entry) => entry.id !== id) });
      const turn = generation;
      if (!state.removes || !owner) return;
      void owner({ remove: { itemId: hexBytes(id) } }).then(() => { if (current(turn)) void refresh(); }, () => { /* hidden here only */ });
    },
    /** Expired items leave the list without asking the hub. */
    expire(): void {
      const at = now();
      if (state.entries.some((entry) => entry.expires <= at)) set({ entries: state.entries.filter((entry) => entry.expires > at) });
    },
    open(): void { opener?.(); },
  };
}

function hexBytes(hex: string): Uint8Array {
  const bytes = new Uint8Array(hex.length / 2);
  for (let i = 0; i < bytes.length; i++) bytes[i] = parseInt(hex.slice(i * 2, i * 2 + 2), 16);
  return bytes;
}

export type SharedClipboard = ReturnType<typeof createSharedClipboard>;

/** The window's one shared clipboard. */
export const sharedClipboard = createSharedClipboard();
