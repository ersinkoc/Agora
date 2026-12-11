// ADR-0151 Amendment A (t-6046): one step as administrator is left on a machine whose login services run the root-owned copy of the
// program, after an update replaced the person's own copy. The machine's card says so with the exact install to copy (the window runs
// nothing, and shows it only as rootStep.ts keeps it), and that the local service needs a restart afterwards; Machines says which
// machines have one left. It goes away when the machine says it runs that version.
import { t } from '../i18n';
import { Callout, CopyChip } from './kit';
import { Icon } from './Icon';
import { isolated } from './pairChoice';
import type { MachineModel } from '../net/view';

/** The card's notice; nothing without a step left. */
export function RootStepNotice({ m }: { m: Pick<MachineModel, 'name' | 'rootStep'> }) {
  if (!m.rootStep) return null;
  return <div data-root-step>
    <Callout tone="info" icon="key" title={t('root-step-title', { name: isolated(m.name) })}>
      <span className="grid gap-1.5 text-xs">
        <CopyChip text={m.rootStep.command} label={t('root-step-copy-label')} oneLine />
        <span>{t('root-step-restart', { version: m.rootStep.build })}</span>
      </span>
    </Callout>
  </div>;
}

/** Machines' line: each machine with a step left, linking to its card. */
export function RootStepLines({ machines }: { machines: readonly MachineModel[] }) {
  const left = machines.filter((m) => m.rootStep);
  if (left.length === 0) return null;
  return <ul className="m-0 grid list-none gap-1 p-0" data-root-step-lines>
    {left.map((m) => <li key={m.id} className="flex flex-wrap items-center gap-x-2 text-sm">
      <Icon name="key" className="size-3.5 shrink-0 text-muted" />
      <span className="min-w-0">{t('root-step-line', { name: isolated(m.name), version: m.rootStep?.build ?? '' })}</span>
      <a className="link" href={`#/machines/${encodeURIComponent(m.id)}`}>{t('root-step-show')}</a>
    </li>)}
  </ul>;
}
