// ADR-0157 Amendment A: on the owner's Projects screen, under each machine, one row per folder of its own projects it could not open
// at its latest start, with why and what to do. A row is a fact of the machine, not a project: it has no start button, is not in the
// person's list, and goes when the machine's next start no longer names it. Only the owner's full window receives the folders.
import { t } from '../i18n';
import { visible } from '../net/hidden';
import type { MachineModel } from '../net/view';

export function MissingProjects({ machines, below = false }: { machines: readonly MachineModel[]; below?: boolean }) {
  const missing = machines.filter((m) => (m.missingProjects?.length ?? 0) > 0);
  if (missing.length === 0) return null;
  // `below`: under the project list, with the list's own gap between them.
  return <div className={below ? 'mt-2 grid gap-2' : 'grid gap-2'} data-missing-projects="">
    {missing.map((m) => <section key={m.id} aria-label={t('projects-missing-machine', { machine: visible(m.name) })}
      className="min-w-0 rounded-m border border-line bg-surface-0 px-3 py-2">
      <h3 className="m-0 text-xs font-semibold text-ink">{t('projects-missing-machine', { machine: visible(m.name) })}</h3>
      <ul className="m-0 grid list-none gap-1.5 p-0 pt-1.5">
        {m.missingProjects?.map((folder) => <li key={folder} className="grid min-w-0 gap-0.5">
          <span dir="ltr" className="break-all text-start text-xs font-medium text-ink">{visible(folder)}</span>
          <span className="text-xs text-muted">{t('projects-missing-why')}</span>
        </li>)}
      </ul>
      <p className="m-0 pt-1.5 text-xs text-muted">{t('projects-missing-fix')}</p>
    </section>)}
  </div>;
}
