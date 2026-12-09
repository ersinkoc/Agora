import * as Dialog from '@radix-ui/react-dialog';
import { useEffect, useRef, useState } from 'react';
import type { agora } from '../gen/agora.js';
import { t } from '../i18n';
import { toHex } from '../net/approval';
import { writeClipboardText } from '../net/clipboard';
import { generateClipboardDeviceKey, openClipboardBody, openClipboardPreview, sealClipboardItem, type ClipboardSealedPart, type ClipboardText } from '../net/clipboardCrypto';
import { clipboardPin, keepClipboardDeviceKey, readClipboardDeviceKey, type StoredClipboardDeviceKey } from '../net/clipboardDevice';
import { clipboardTransport } from '../net/clipboardTransport';
import type { ClipboardPaste } from '../net/clipboardTarget';
import { hubNow } from '../net/hubClock';
import { Button } from './kit';
import { fitsClipboardText } from './clipboardShare';

type Transport = ReturnType<typeof clipboardTransport>;
type Directory = agora.v1.IClipboardDevicesResult;
type Listing = agora.v1.IClipboardListResult;
type Entry = { id: Uint8Array; at: number; expires: number; preview: string; source?: string };

function fromEnvelope(bytes?: Uint8Array | null): ClipboardSealedPart {
  if (!bytes || bytes.length < 28) throw new TypeError('clipboard envelope');
  return { iv: bytes.slice(0, 12), ciphertext: bytes.slice(12) };
}

function envelope(part: ClipboardSealedPart): Uint8Array {
  const bytes = new Uint8Array(part.iv.length + part.ciphertext.length);
  bytes.set(part.iv);
  bytes.set(part.ciphertext, part.iv.length);
  return bytes;
}

async function keyFingerprint(key: Uint8Array): Promise<string> {
  return toHex(new Uint8Array(await crypto.subtle.digest('SHA-256', new Uint8Array(key)))).slice(0, 24);
}

function recipientsOf(directory: Directory) {
  return (directory.devices ?? []).flatMap((device) => device.enrolled && device.deviceId && device.encryptionPublicKey
    ? [{ deviceId: device.deviceId, publicKeySpki: device.encryptionPublicKey }] : []);
}

export function ClipboardDialog({ deviceId, send, initialDraft, paste, onRefused, denied, close, onEnrollment }: {
  deviceId: string; send: Transport; initialDraft?: ClipboardText; paste?: ClipboardPaste; onRefused: () => void;
  denied: boolean; close: () => void; onEnrollment: (enrolled: boolean) => void;
}) {
  const [key, setKey] = useState<StoredClipboardDeviceKey>();
  const [directory, setDirectory] = useState<Directory>();
  const [fingerprints, setFingerprints] = useState<ReadonlyMap<string, string>>(new Map());
  const [matched, setMatched] = useState<ReadonlySet<string>>(new Set());
  const [listing, setListing] = useState<Listing>();
  const [entries, setEntries] = useState<Entry[]>([]);
  const [text, setText] = useState('');
  const [draft, setDraft] = useState(initialDraft);
  const [opened, setOpened] = useState<{ text: string; entry: Entry }>();
  const [notice, setNotice] = useState<string | undefined>(() => denied ? 'clipboard-window-target-unavailable' : undefined);
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState(false);
  const inFlight = useRef(false);
  const generation = useRef(0);
  const input = useRef<HTMLTextAreaElement>(null);
  const enrolled = directory?.devices?.some((device) => device.deviceId === deviceId && device.enrolled);
  const known = directory?.devices ?? [];
  const recipientsMatched = known.every((device) => !device.enrolled || device.deviceId === deviceId
    || (device.deviceId && matched.has(device.deviceId)));
  const valid = (turn: number) => generation.current === turn;
  const fits = (value: string) => {
    if (fitsClipboardText(value)) return true;
    setNotice('clipboard-window-too-large');
    return false;
  };

  async function loadEntries(local: StoredClipboardDeviceKey, turn: number) {
    const response = (await send({ list: {} }))?.list;
    if (!response) throw new TypeError('clipboard list');
    const reader = { deviceId, privateKey: local.privateKey };
    const previews = await Promise.all((response.items ?? []).map(async (item) => {
      if (!item.itemId || !item.sealedKey) return undefined;
      try {
        const preview = await openClipboardPreview(toHex(item.itemId), reader, fromEnvelope(item.sealedPreview), item.sealedKey);
        return { id: item.itemId, at: Number(item.createdAtMs), expires: Number(item.expiresAtMs), preview: preview.text, source: preview.source?.agent ?? preview.source?.device };
      } catch { return undefined; }
    }));
    if (!valid(turn)) return;
    setListing(response);
    const visible = previews.filter((entry) => entry !== undefined);
    setEntries(visible);
    setOpened((previous) => previous && visible.some((entry) => toHex(entry.id) === toHex(previous.entry.id)) ? previous : undefined);
  }

  async function loadDirectory(local: StoredClipboardDeviceKey, turn: number, enroll: boolean) {
    const response = (await send(enroll ? { enroll: { encryptionPublicKey: local.publicKeySpki } } : { devices: {} }))?.devices;
    if (!response) throw new TypeError('clipboard directory');
    const mine = response.devices?.find((device) => device.deviceId === deviceId);
    if (!mine?.encryptionPublicKey || toHex(mine.encryptionPublicKey) !== toHex(local.publicKeySpki)) throw new TypeError('clipboard device');
    const marks = await Promise.all((response.devices ?? []).map(async (device) => {
      if (!device.deviceId || !device.encryptionPublicKey) throw new TypeError('clipboard device');
      const fingerprint = await keyFingerprint(device.encryptionPublicKey);
      return { id: device.deviceId, fingerprint, matched: await clipboardPin(deviceId, device.deviceId) === fingerprint };
    }));
    if (!valid(turn)) return;
    setDirectory(response);
    onEnrollment(!!mine.enrolled);
    setFingerprints(new Map(marks.map(({ id, fingerprint }) => [id, fingerprint])));
    setMatched(new Set(marks.filter((mark) => mark.matched).map((mark) => mark.id)));
    if (mine.enrolled) await loadEntries(local, turn);
  }

  useEffect(() => {
    const turn = ++generation.current;
    void readClipboardDeviceKey(deviceId).then(async (local) => {
      if (!valid(turn)) return;
      if (!local) {
        onEnrollment(false);
        if (initialDraft) setNotice('clipboard-window-local-only');
        return;
      }
      setKey(local);
      await loadDirectory(local, turn, false);
    }).catch(() => {
      if (valid(turn)) { onEnrollment(false); setNotice('clipboard-window-error'); }
    }).finally(() => { if (valid(turn)) setLoading(false); });
    return () => { generation.current++; };
  // The dialog is scoped to the mounted device and transport. A sign-out unmounts it.
  // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [deviceId, send]);

  // Expiry continues while the user is reading an item.
  useEffect(() => {
    const next = Math.min(...entries.map((entry) => entry.expires), opened?.entry.expires ?? Infinity);
    if (!Number.isFinite(next)) return;
    const timer = window.setTimeout(() => {
      const now = hubNow();
      setEntries((previous) => previous.filter((entry) => entry.expires > now));
      setOpened((previous) => previous && previous.entry.expires > now ? previous : undefined);
    }, Math.max(0, next - hubNow()));
    return () => window.clearTimeout(timer);
  }, [entries, opened]);

  function run(action: (turn: number) => Promise<void>) {
    if (inFlight.current) return;
    inFlight.current = true;
    const turn = generation.current;
    setBusy(true);
    setNotice(undefined);
    void action(turn).catch(() => { if (valid(turn)) setNotice('clipboard-window-error'); }).finally(() => {
      inFlight.current = false;
      if (valid(turn)) setBusy(false);
    });
  }

  const enable = () => run(async (turn) => {
    const local = key ?? await keepClipboardDeviceKey(deviceId, await generateClipboardDeviceKey());
    if (!valid(turn)) return;
    setKey(local);
    await loadDirectory(local, turn, true);
  });

  async function addText(item: ClipboardText, turn: number) {
    if (!key || !directory || !listing || !enrolled || !recipientsMatched || !fits(item.text)) return;
    if (!item.text) {
      setNotice('clipboard-window-no-text');
      return;
    }
    const recipients = recipientsOf(directory);
    if (draft) {
      // The confirmed offer must have the same audience the dialog showed. The signed put also
      // carries this revision, so a change between verification and storage is refused at the hub.
      const current = (await send({ devices: {} }))?.devices;
      if (!valid(turn)) return;
      const currentRecipients = current ? recipientsOf(current) : [];
      const currentKeys = new Map(currentRecipients.map((recipient) => [recipient.deviceId, toHex(recipient.publicKeySpki)]));
      if (currentKeys.get(deviceId) !== toHex(key.publicKeySpki)) onEnrollment(false);
      if (!current || String(current.membershipRevision) !== String(directory.membershipRevision) ||
          currentRecipients.length !== recipients.length ||
          recipients.some((recipient) => currentKeys.get(recipient.deviceId) !== toHex(recipient.publicKeySpki))) {
        setNotice('clipboard-window-error');
        return;
      }
    }
    const itemId = crypto.getRandomValues(new Uint8Array(16));
    const sealed = await sealClipboardItem(toHex(itemId), item, recipients);
    if (!valid(turn)) return;
    await send({ put: {
      itemId, expectedMembershipRevision: directory.membershipRevision, expectedClearGeneration: listing.clearGeneration,
      sealedPreview: envelope(sealed.preview), sealedBody: envelope(sealed.body),
      recipients: sealed.wraps.map((wrap) => ({ deviceId: wrap.deviceId, sealedKey: wrap.wrappedKey })),
    } });
    if (!valid(turn)) return;
    setText('');
    setDraft(undefined);
    await loadEntries(key, turn);
  }

  const take = (entry: Entry) => run(async (turn) => {
    if (!key) return;
    setOpened(undefined);
    const response = (await send({ take: { itemId: entry.id } }))?.take;
    if (!response?.sealedKey || !response.itemId || toHex(response.itemId) !== toHex(entry.id)) throw new TypeError('clipboard entry');
    const body = await openClipboardBody(toHex(entry.id), { deviceId, privateKey: key.privateKey }, fromEnvelope(response.sealedBody), response.sealedKey);
    if (valid(turn)) setOpened({ text: body, entry });
  });

  return (
    <Dialog.Root open onOpenChange={(open) => { if (!open) close(); }}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-40 bg-surface-0/70 backdrop-blur-xs" />
        <Dialog.Content className="fixed left-1/2 top-1/2 z-50 grid max-h-[85dvh] w-[min(36rem,calc(100%-2rem))] -translate-x-1/2 -translate-y-1/2 gap-3 overflow-auto rounded-l border border-line bg-surface-raised p-5 text-ink shadow-pop">
          <div className="flex items-center justify-between gap-2">
            <Dialog.Title className="m-0 text-title">{t('clipboard-window-title')}</Dialog.Title>
            <Dialog.Close asChild><Button>{t('clipboard-window-close')}</Button></Dialog.Close>
          </div>
          <Dialog.Description className="m-0 text-sm text-muted">{t('clipboard-window-description')}</Dialog.Description>
          {loading && <p role="status">{t('clipboard-window-loading')}</p>}
          {!loading && !directory && !draft && <Button variant="primary" disabled={busy} onClick={enable}>{t('clipboard-window-enable')}</Button>}
          {directory && !enrolled && <>
            <p className="m-0 text-sm">{t('clipboard-window-pending')}</p>
            <code>{fingerprints.get(deviceId)}</code>
            <Button disabled={busy} onClick={() => run(async (turn) => { if (key) await loadDirectory(key, turn, false); })}>{t('clipboard-window-refresh')}</Button>
          </>}
          {enrolled && <>
            <details className="rounded-s border border-line p-2" open={known.some((device) => device.deviceId !== deviceId && (!device.enrolled || !matched.has(device.deviceId ?? '')))}>
              <summary>{t('clipboard-window-devices')}</summary>
              <p className="mb-2 mt-1 text-sm text-muted">{t('clipboard-window-my-code')} <code>{fingerprints.get(deviceId)}</code></p>
              {known.filter((device) => device.deviceId !== deviceId).map((device) => <div key={device.deviceId} className="flex flex-wrap items-center gap-2 py-1">
                <code>{fingerprints.get(device.deviceId ?? '')}</code>
                {device.enrolled && matched.has(device.deviceId ?? '') ? <span>{t('clipboard-window-device-verified')}</span> : <>
                  <span>{t('clipboard-window-confirm-device')}</span>
                  <Button disabled={busy} onClick={() => run(async (turn) => {
                    const id = device.deviceId;
                    const fingerprint = id && fingerprints.get(id);
                    if (!key || !id || !fingerprint) return;
                    if (!device.enrolled) {
                      await send({ approve: { deviceId: id, encryptionPublicKey: device.encryptionPublicKey } });
                    }
                    if (!valid(turn)) return;
                    await clipboardPin(deviceId, id, fingerprint);
                    if (valid(turn)) await loadDirectory(key, turn, false);
                  })}>{t('clipboard-window-matching')}</Button>
                </>}
                <Button disabled={busy} onClick={() => run(async (turn) => {
                  if (!key || !device.deviceId) return;
                  await send({ revoke: { deviceId: device.deviceId } });
                  if (valid(turn)) await loadDirectory(key, turn, false);
                })}>{t('clipboard-window-remove-device')}</Button>
              </div>)}
            </details>
            {draft?.source?.agent && <p className="m-0 text-sm text-muted" dir="auto">{t('clipboard-window-share-source', { agent: draft.source.agent })}</p>}
            <label className="grid gap-1 text-sm">{t(draft ? 'clipboard-window-share-preview' : 'clipboard-window-add-label')}
              <textarea ref={input} rows={3} value={draft?.text ?? text} readOnly={!!draft} onChange={(event) => {
                if (fits(event.target.value)) { setText(event.target.value); setNotice(undefined); }
              }} className="rounded-s border border-line bg-surface-0 p-2" />
            </label>
            <div className="flex flex-wrap gap-2">
              {!draft && <Button disabled={busy || !listing || !recipientsMatched} onClick={() => run(async (turn) => {
                let copied: string;
                try { copied = await navigator.clipboard.readText(); }
                catch {
                  if (valid(turn)) {
                    input.current?.focus();
                    setNotice('clipboard-window-native-paste');
                  }
                  return;
                }
                if (valid(turn)) await addText({ text: copied }, turn);
              })}>{t('clipboard-window-read')}</Button>}
              <Button variant="primary" className={draft ? 'max-md:min-h-[var(--tap)]' : undefined}
                disabled={busy || !(draft?.text ?? text) || !listing || !recipientsMatched}
                onClick={() => run((turn) => addText(draft ?? { text }, turn))}>{t('clipboard-window-add')}</Button>
              <Button disabled={busy} onClick={() => run(async (turn) => { if (key) await loadDirectory(key, turn, false); })}>{t('clipboard-window-refresh')}</Button>
              <Button disabled={busy || !entries.length} onClick={() => run(async (turn) => {
                if (!key) return;
                await send({ clear: {} });
                if (!valid(turn)) return;
                setOpened(undefined);
                await loadEntries(key, turn);
              })}>{t('clipboard-window-clear')}</Button>
            </div>
            {entries.length === 0 && <p className="m-0 text-sm text-muted">{t('clipboard-window-empty')}</p>}
            {entries.length > 0 && <ul className="grid list-none gap-2 p-0">{entries.map((entry) => (
              <li key={toHex(entry.id)} className="flex min-w-0 items-center gap-2 rounded-s border border-line p-2">
                <span className="min-w-0 flex-1 truncate" dir="auto">{entry.preview}</span>
                <time dateTime={new Date(entry.at).toISOString()} className="shrink-0 text-xs text-muted">{new Intl.DateTimeFormat(undefined, { timeStyle: 'short' }).format(entry.at)}</time>
                {entry.source && <span className="truncate text-xs text-muted" dir="auto">{entry.source}</span>}
                <Button disabled={busy} onClick={() => take(entry)}>{t('clipboard-window-open-item')}</Button>
              </li>
            ))}</ul>}
            {opened !== undefined && <div className="flex flex-col gap-2">
              <textarea aria-label={t('clipboard-window-open-item')} value={opened.text} readOnly rows={3} className="rounded-s border border-line bg-surface-0 p-2" />
              <Button variant="primary" disabled={busy} onClick={() => run(async (turn) => {
                await writeClipboardText(opened.text);
                if (valid(turn)) setNotice('clipboard-window-copied');
              })}>{t('clipboard-window-copy-here')}</Button>
              {paste && <Button disabled={busy} onClick={() => {
                if (paste(opened.text, onRefused)) close();
                else setNotice('clipboard-window-target-unavailable');
              }}>{t('clipboard-window-paste-here')}</Button>}
            </div>}
          </>}
          {notice && <p role="status" className="m-0 text-sm">{t(notice)}</p>}
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
