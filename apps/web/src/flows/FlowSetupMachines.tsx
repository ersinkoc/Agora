import { useId, useRef, useState } from 'react';
import { Icon } from '../components/Icon';
import { MachineFlowPermission, machineFlowPermissionLabel } from '../components/MachineFlow';
import { Button } from '../components/kit';
import { t } from '../i18n';
import { visible } from '../net/hidden';
import type { FlowMachine } from './flowSource';

export interface FlowMachineWarning {
  kind: 'off' | 'no-checks';
  slot?: string;
  text: string;
  targets: readonly string[];
}

export function FlowSetupMachines({ machines, owner, warnings, onDevice }: {
  machines: readonly FlowMachine[];
  owner: boolean;
  warnings: readonly FlowMachineWarning[];
  /** Leaves Set up for this device's page, after the question about unsaved changes. */
  onDevice: () => void;
}) {
  const [selected, setSelected] = useState<string>();
  const rows = useRef(new Map<string, HTMLLIElement>());
  const panelId = useId();
  return <>
    {warnings.length > 0 && <div className="grid gap-2">
      {warnings.map((warning) => {
        const targets = owner ? machines.filter((machine) => warning.targets.includes(machine.id)) : [];
        return <div key={warning.slot ?? warning.kind} className="flow-replace flex-col" data-flow-machine-warn={warning.kind}>
          <p role="alert" className="m-0 flex items-start gap-2"><Icon name="warn" className="size-4 flex-none text-danger" /><span className="min-w-0 wrap-anywhere">{warning.text}</span></p>
          {targets.length > 0 && <div className="flex flex-wrap gap-2 ps-6">{targets.map((machine) =>
            <Button key={machine.id} size="sm" className="h-auto min-h-8 max-w-full py-1 whitespace-normal wrap-anywhere pointer-coarse:min-h-11" onClick={() => {
              setSelected(machine.id);
              rows.current.get(machine.id)?.querySelector('button')?.focus();
            }}>{t('machine-manage-name', { name: visible(machine.name) })}</Button>)}</div>}
        </div>;
      })}
    </div>}
    <ul className="m-0 grid list-none p-0">
      {machines.map((machine) => {
        const expanded = owner && selected === machine.id;
        return <li key={machine.id} className="flow-row" data-flow-machine={machine.choice} ref={(row) => {
          if (row) rows.current.set(machine.id, row);
          else rows.current.delete(machine.id);
        }}>
          <Icon name={machine.online !== false && machine.choice === 'off' ? 'shieldOff' : 'machine'} className="size-4 text-muted" />
          <span className="grid min-w-0">
            <span className="truncate">{visible(machine.name)}</span>
            <span className="text-caption text-muted">{machineFlowPermissionLabel(machine)}</span>
            {machine.untrusted && machine.choice !== 'off' && <span className="mt-1 grid justify-items-start gap-1 text-caption" data-flow-machine-untrusted="">
              {t('flow-machine-untrusted')}
              <Button size="sm" onClick={onDevice}>{t('device-link')}</Button>
            </span>}
          </span>
          {owner && <Button size="sm" aria-expanded={expanded} aria-controls={expanded ? panelId : undefined}
            aria-label={t('machine-manage-name', { name: visible(machine.name) })}
            onClick={() => setSelected(expanded ? undefined : machine.id)}>{t('shell-machine-manage')}</Button>}
          {expanded && <div id={panelId} className="col-span-full min-w-0"><MachineFlowPermission machine={machine} owner /></div>}
        </li>;
      })}
    </ul>
  </>;
}
