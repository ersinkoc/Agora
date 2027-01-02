import { t } from '../i18n';
import { sharesName } from '../model';
import { visible } from '../net/hidden';
import type { BoardModel } from '../net/view';
import { Icon } from './Icon';
import { Tag } from './kit';

export function ProjectBoard({ board, showIdentity, onOpen }: {
  board: BoardModel;
  showIdentity?: boolean;
  onOpen: (trigger: HTMLButtonElement) => void;
}) {
  const machines = new Set(board.folders.map(folder => folder.nodeId)).size;
  return <button type="button" data-project-id={board.projectId} aria-haspopup="dialog"
    className="ide-row min-h-12 w-full items-center gap-2 rounded-m border border-edge bg-surface-0 px-3 py-2 text-start" onClick={e => onOpen(e.currentTarget)}>
    <Icon name="folder" className="size-4 shrink-0 text-muted" />
    <span className="grid min-w-0 flex-1 gap-0.5">
      <span dir="auto" className="truncate text-xs font-semibold text-ink" title={visible(board.project)}>{visible(board.project)}</span>
      {showIdentity && <span dir="ltr" className="break-all font-mono text-xs text-muted" title={visible(board.projectId)}>{visible(board.projectId)}</span>}
      {board.writer ? <span className="truncate text-xs text-muted" dir="auto">{visible(board.writer.name)}</span>
        : machines > 0 && <span className="text-xs text-muted">{t('projects-machines', { count: machines })}</span>}
    </span>
    <Tag>{t('projects-task-count', { count: board.tasks.length })}</Tag>
    <Icon name="chevron" className="size-3.5 shrink-0 text-muted rtl:rotate-180" />
  </button>;
}

export function ProjectWorkspaces({ board, machines }: {
  board: BoardModel;
  machines: readonly { id: string; name: string }[];
}) {
  return <div className="page-part mx-auto grid w-full max-w-3xl content-start gap-4 p-4">
    <section className="kit-card min-w-0 gap-2">
      <h3 className="m-0 text-sm font-semibold normal-case tracking-normal">{t('board-project-folders', { count: board.folders.length })}</h3>
      {board.folders.length === 0 ? <p className="m-0 text-xs text-muted">{t('projects-no-folders')}</p> :
        <ul className="m-0 grid list-none gap-2 p-0 text-xs">
          {board.folders.map(folder => <li key={`${folder.nodeId}\u0000${folder.path}`} className="grid min-w-0 gap-0.5 border-t border-edge pt-2">
            <span className="break-words font-medium">{sharesName({ id: folder.nodeId, name: folder.machine }, machines) ? t('machine-name-id', { name: visible(folder.machine), id: visible(folder.nodeId) }) : visible(folder.machine)}</span>
            <code dir="ltr" className="select-text break-all text-muted">{visible(folder.path)}</code>
          </li>)}
        </ul>}
    </section>
    {board.leases.length > 0 && <section className="kit-card min-w-0 gap-2">
      <h3 className="m-0 text-sm font-semibold normal-case tracking-normal">{t('projects-locked-files')}</h3>
      <ul className="m-0 grid list-none gap-2 p-0 text-xs text-muted">
        {board.leases.map(lease => <li key={`${lease.holder}\u0000${lease.path}`} className="flex flex-wrap justify-between gap-x-3 gap-y-1 border-t border-edge pt-2">
          <code dir="ltr" className="min-w-0 select-text break-all">{visible(lease.path)}</code><span className="break-all">{visible(lease.holder)}</span>
        </li>)}
      </ul>
    </section>}
    <section className="min-w-0 px-1 text-xs text-muted">
      <h3 className="m-0 text-xs font-medium normal-case tracking-normal">{t('board-project-identity')}</h3>
      <code dir="ltr" className="select-text break-all">{visible(board.projectId)}</code>
    </section>
  </div>;
}
