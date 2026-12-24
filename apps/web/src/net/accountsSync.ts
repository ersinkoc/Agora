// Keeping the owner's words about accounts (ADR-0156 Amendment A, `accounts.ts`) the same on all their devices: the hub keeps them under the
// key `usage_accounts`, opaque to it. Read, merge and write as for the agent names (ADR-0140, `settingsSync.ts`): by word the later `at`
// wins, the hub's on a tie; a newer format is left alone; another person's value replaces this browser's; an older hub, which refuses the
// key, leaves the words in this browser and says nothing.
import { SAFE } from '../plugins/safe';
import { type AccountEntry, latestAccounts, accountsTab, accountsValue, applyAccounts, mergeAccounts, readAccounts, subscribeAccounts } from './accountWords';
import { type KeyedCodec, type SyncEnv, createKeyedSync } from './settingsSync';

export const SETTINGS_KEY = 'usage_accounts';
/** The tag of the person whose words this browser last synced with (`UserSettingsValue.tag`). */
export const TAG_KEY = 'agora.accounts.sync.tag.v1';

const same = (a: ReadonlyMap<string, AccountEntry>, b: ReadonlyMap<string, AccountEntry>) => JSON.stringify(accountsValue(a)) === JSON.stringify(accountsValue(b));

export const ACCOUNTS: KeyedCodec<AccountEntry> = {
  key: SETTINGS_KEY,
  tagKey: TAG_KEY,
  read: (text) => {
    const r = readAccounts(text);
    return r.ok ? { ok: true, remote: { items: r.remote.words, ...(r.remote.extra ? { extra: r.remote.extra } : {}) } } : r;
  },
  value: accountsValue,
  merge: (local, remote, limit) => mergeAccounts(local, { words: remote.items, ...(remote.extra ? { extra: remote.extra } : {}) }, limit),
  same,
};

export function createAccountsSync(env: SyncEnv<AccountEntry>) {
  return createKeyedSync(ACCOUNTS, env);
}
export type AccountsSync = ReturnType<typeof createAccountsSync>;

type KV = Pick<Storage, 'getItem' | 'setItem' | 'removeItem'>;
function storage(): KV | undefined {
  try { return typeof window !== 'undefined' ? window.localStorage : undefined; } catch { return undefined; }
}
// Safe mode (ADR-0114) never syncs.
export const accountsSync: AccountsSync = createAccountsSync({
  store: { snapshot: latestAccounts, apply: (items) => applyAccounts(items), subscribe: subscribeAccounts },
  kv: SAFE ? undefined : storage(),
  safe: SAFE,
});

/** Another tab of this browser signing in as someone else stops this window's syncing at once. */
export function initAccountsSync() {
  accountsTab.watch(accountsSync, latestAccounts);
  window.addEventListener('storage', (e) => { if (e.key === null || e.key === TAG_KEY) accountsSync.tagChanged(); });
}
