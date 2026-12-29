import type { MachineModel } from '../net/view';
import { machineUpdateLine } from '../net/machineUpdateStatus';
import { visible } from '../net/hidden';
import { t } from '../i18n';
import { Icon } from './Icon';

/** The same held update words on the All list and the phone's existing cards, with no command or additional control. */
export function MachineUpdateStatus({ machine, now, live, className = '' }: { machine: MachineModel; now: number; live: boolean; className?: string }) {
  const update = machineUpdateLine(machine, now, live);
  if (!update) return null;
  return <p className={`machine-update-status ${className}`.trim()} data-machine-update={update.kind} role="status" aria-atomic="true">
    <Icon name={update.kind === 'done' ? 'check' : update.kind === 'failed' ? 'warn' : update.kind === 'working' ? 'download' : 'info'} />
    <span><span className="sr-only">{t('machine-list-update-machine', { machine: visible(machine.name) })} </span><span data-machine-update-words>{update.text}</span></span>
  </p>;
}
