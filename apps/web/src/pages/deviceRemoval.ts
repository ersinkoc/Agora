import { t } from '../i18n';
import { deviceLabel } from '../net/devices';
import type { agora } from '../gen/agora.js';
import { isolated } from '../components/pairChoice';
import type { MyDevice } from './DevicePage';

export type Removal = boolean | 'lost' | { endedSignIns: number };

// An older hub returns Empty. An empty DeviceRevokeResult, however, means zero.
export function removalResult(ok: agora.v1.CommandOk.$Properties): Removal {
  return ok.deviceRevoke ? { endedSignIns: ok.deviceRevoke.endedSignIns ?? 0 } : true;
}

export function removalQuestion(target: MyDevice, others: readonly MyDevice[], here?: string): string {
  const count = target.signIns;
  if (count == null) return t('device-remove-body');
  if (count === 0) return t('device-remove-none');
  const shared = new Set(target.sameSignIn);
  const words: string[] = [];
  if (here && shared.has(here)) words.push(t('device-remove-same-window'));
  words.push(t('device-remove-paired', { count }));
  for (const other of others) {
    if (other.id === here || other.id === target.id || other.removed || !shared.has(other.id)) continue;
    words.push(t('device-remove-same-browser', { name: isolated(deviceLabel(other.name, other.id)) }));
  }
  return words.join(' ');
}
