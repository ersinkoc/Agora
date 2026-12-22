import { useEffect, useRef, useState } from 'react';
import { t } from '../i18n';
import { copyOrSay } from '../net/copyRefused';
import { desktopFlow } from '../net/desktopFlow';
import { machineFlowChoice } from '../net/flowLive';
import { visible } from '../net/hidden';
import type { MachineModel } from '../net/view';
import type { FlowMachine, MachineFlowChoice } from '../flows/flowSource';
import { Icon } from './Icon';
import { Button, Pill } from './kit';

const modeLabel: Record<MachineFlowChoice, string> = {
  off: 'machine-flow-off',
  give: 'machine-flow-give',
  give_and_check: 'machine-flow-check',
};
const modes: MachineFlowChoice[] = ['off', 'give', 'give_and_check'];
const commandFor = (mode: MachineFlowChoice) => `agora node flow ${mode}`;

export function machineFlowPermissionLabel({ choice, online }: Pick<FlowMachine, 'choice' | 'online'>): string {
  return t(online === false ? 'machine-flow-unavailable' : modeLabel[choice]);
}

export function MachineFlow({ machine, owner, live }: { machine: MachineModel; owner: boolean; live: boolean }) {
  return <MachineFlowPermission machine={{
    id: machine.id, name: machine.name, os: machine.os, online: machine.online && live,
    choice: machineFlowChoice(machine.capabilities),
  }} owner={owner} />;
}

export function MachineFlowPermission({ machine, owner }: { machine: FlowMachine; owner: boolean }) {
  const [copied, setCopied] = useState<MachineFlowChoice>();
  const current = machine.choice;
  const known = machine.online !== false;
  const [local, setLocal] = useState(false);
  const [opening, setOpening] = useState(false);
  const [openFailed, setOpenFailed] = useState(false);
  const openingRef = useRef(false);
  const genRef = useRef(0);
  useEffect(() => {
    genRef.current += 1;
    openingRef.current = false;
    setOpening(false);
    setOpenFailed(false);
    setCopied(undefined);
    return () => {
      genRef.current += 1;
      openingRef.current = false;
    };
  }, [machine.id]);
  useEffect(() => {
    setLocal(false);
    if (!machine.online || !owner) return;
    let active = true;
    void desktopFlow(machine.id, false).then((available) => { if (active) setLocal(available); }, () => { if (active) setLocal(false); });
    return () => { active = false; };
  }, [machine.online, owner, machine.id]);
  const copyCommand = async (value: MachineFlowChoice, command: string) => {
    const gen = genRef.current;
    const ok = await copyOrSay(command);
    if (genRef.current === gen) setCopied(ok ? value : undefined);
  };
  const openLocal = async () => {
    if (openingRef.current) return;
    openingRef.current = true;
    const gen = genRef.current;
    setOpening(true);
    try {
      const ok = await desktopFlow(machine.id, true);
      if (genRef.current === gen) setOpenFailed(!ok);
    } finally {
      if (genRef.current === gen) {
        openingRef.current = false;
        setOpening(false);
      }
    }
  };
  const path = machine.os === 'windows' ? '%USERPROFILE%\\.agora\\data\\policy' : '~/.agora/data/policy';
  const canChangeLocally = machine.online === true && local;
  const commands = <div className="grid min-w-0 gap-3 wrap-anywhere">
    <p className="m-0 text-xs text-muted">{t('machine-flow-run-on', { machine: visible(machine.name) })}</p>
    <ul className="m-0 grid list-none gap-1 p-0">
      {modes.map((value) => {
        const command = commandFor(value);
        return <li key={value} className="flex min-w-0 flex-wrap items-center justify-between gap-2 border-t border-line pt-2">
          <span className="grid gap-1 text-xs"><b>{t(modeLabel[value])}</b><code dir="ltr" className="text-muted">{command}</code></span>
          <Button size="sm" variant="ghost" aria-label={t('machine-flow-copy', { value: command })} onClick={() => void copyCommand(value, command)}><Icon name="copy" className="size-3.5" />{t(copied === value ? 'machine-flow-copied' : 'machine-flow-copy-button')}</Button>
        </li>;
      })}
    </ul>
    <p className="sr-only" aria-live="polite">{copied && t('machine-flow-copied-line', { value: commandFor(copied) })}</p>
    <p className="m-0 text-xs text-muted">{t('machine-flow-reconnect')}</p>
    <details className="border-t border-line pt-2">
      <summary className="cursor-pointer text-xs"><code dir="ltr">{path}</code></summary>
      <div className="mt-2 grid gap-2 text-xs text-muted">
        <p className="m-0">{t('machine-flow-edit')}</p>
        <ul className="m-0 grid list-none gap-1 p-0">
          {modes.map((value) => <li key={value}><code dir="ltr">{`flow = ${value}`}</code></li>)}
        </ul>
        <p className="m-0">{t('machine-flow-custom-path')}</p>
      </div>
    </details>
  </div>;
  return <section className="kit-card grid min-w-0 content-start gap-3" aria-label={t('machine-flow-title')}>
    <div className="flex flex-wrap items-center justify-between gap-2">
      <h3 className="machine-section-title"><Icon name="flow" className="size-4 text-muted" />{t('machine-flow-title')}</h3>
      <Pill tone={known && current !== 'off' ? 'finished' : 'plain'}>{machineFlowPermissionLabel(machine)}</Pill>
    </div>
    {owner && (canChangeLocally ? <>
      <div className="flex flex-wrap items-center gap-2">
        <Button size="sm" variant="primary" disabled={opening} onClick={() => void openLocal()}>{t('machine-flow-change')}</Button>
        {openFailed && <span className="text-xs text-muted" role="status">{t('machine-flow-open-failed')}</span>}
      </div>
      <details className="border-t border-line pt-2">
        <summary className="cursor-pointer text-xs">{t('machine-flow-terminal')}</summary>
        <div className="mt-2">{commands}</div>
      </details>
    </> : commands)}
  </section>;
}
