export interface StoredClipboardDeviceKey {
  privateKey: CryptoKey;
  publicKeySpki: Uint8Array;
}

const KEYS = 'keys';
const PINS = 'pins';

function open(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const request = indexedDB.open('agora-private-clipboard', 2);
    request.onupgradeneeded = (event) => {
      if (event.oldVersion < 1) request.result.createObjectStore(KEYS);
      request.result.createObjectStore(PINS);
    };
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });
}

export async function readClipboardDeviceKey(deviceId: string): Promise<StoredClipboardDeviceKey | undefined> {
  const db = await open();
  try {
    return await new Promise((resolve, reject) => {
      const request = db.transaction(KEYS, 'readonly').objectStore(KEYS).get(deviceId);
      request.onsuccess = () => resolve(request.result);
      request.onerror = () => reject(request.error);
    });
  } finally { db.close(); }
}

/** Save only if another window did not already create a key for this device. */
export async function keepClipboardDeviceKey(deviceId: string, candidate: StoredClipboardDeviceKey): Promise<StoredClipboardDeviceKey> {
  const db = await open();
  try {
    return await new Promise((resolve, reject) => {
      const transaction = db.transaction(KEYS, 'readwrite');
      const store = transaction.objectStore(KEYS);
      const request = store.get(deviceId);
      let chosen = candidate;
      request.onsuccess = () => {
        if (request.result) chosen = request.result;
        else store.add(candidate, deviceId);
      };
      transaction.oncomplete = () => resolve(chosen);
      transaction.onabort = () => reject(transaction.error);
    });
  } finally { db.close(); }
}


/** These pins are local to the person-confirmed device. A server listing cannot add or replace them. */
export async function clipboardPin(deviceId: string, peer: string, fingerprint?: string): Promise<string | undefined> {
  const db = await open();
  try {
    return await new Promise((resolve, reject) => {
      const transaction = db.transaction(PINS, fingerprint === undefined ? 'readonly' : 'readwrite');
      const store = transaction.objectStore(PINS);
      const key = [deviceId, peer];
      const request = fingerprint === undefined ? store.get(key) : store.put(fingerprint, key);
      transaction.oncomplete = () => resolve(fingerprint === undefined ? request.result : fingerprint);
      transaction.onabort = () => reject(transaction.error);
    });
  } finally { db.close(); }
}
