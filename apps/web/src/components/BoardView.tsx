// A project's board in a dialog of its own, with the project's other sections as tabs.
import { BoardNoticesContext, BoardPickupContext, BoardReviewSwitchContext, ProjectGitHubContext } from './boardContexts';
import { useTeamTab } from './teamSource';
import * as Dialog from '@radix-ui/react-dialog';
import { useContext, useId, useRef, useState } from 'react';
import { t } from '../i18n';
import type { BoardModel } from '../net/view';
import { belowAnotherDialog } from './dialogStack';
import { Icon } from './Icon';
import { BoardPickup } from './BoardPickup';
import { BoardNotices } from './BoardNotices';
import { BoardReviewSwitch } from './BoardReviewSwitch';
import { ProjectWorkspaces } from './ProjectBoard';
import { ProjectTeam } from './ProjectTeam';
import { ProjectGitHub } from './ProjectGitHub';
import { visible } from '../net/hidden';
import { FlowPage } from '../flows/FlowPage';
import { flowKey as flowKeyOf, useProjectFlow } from '../flows/flowSource';
import { BoardRecovery } from './BoardRecover';
import { BoardColumns } from './BoardBody';

const PROJECT_TABS = { tasks: 'projects-tab-tasks', team: 'projects-tab-team', flow: 'flow-row', workspaces: 'projects-tab-workspaces', github: 'projects-tab-github', settings: 'projects-tab-settings' } as const;
type ProjectTab = keyof typeof PROJECT_TABS;

export function BoardView({ board, machines = board.folders.map(f => ({ id: f.nodeId, name: f.machine })), start = 'tasks', onClose, returnFocus, onNavigate }: {
  board: BoardModel;
  machines?: readonly { id: string; name: string }[];
  /** The tab it opens on, where the board offers it. */
  start?: ProjectTab;
  onClose: () => void;
  returnFocus?: HTMLElement | SVGElement;
  onNavigate?: () => void;
}) {
  const content = useRef<HTMLDivElement>(null);
  const navigated = useRef(false);
  const id = useId();
  const notices = useContext(BoardNoticesContext);
  const pickup = useContext(BoardPickupContext);
  const review = useContext(BoardReviewSwitchContext);
  const github = useContext(ProjectGitHubContext);
  const team = useTeamTab(board);
  // t-6003 S3b-3c-3: a machine's own board is shown here only (Board's side lists the hub's copy), so its Flow page is a tab here.
  const flow = useProjectFlow(flowKeyOf(board)).offered;
  const tabs: ProjectTab[] = ['tasks', ...(team ? ['team' as const] : []), ...(flow ? ['flow' as const] : []), 'workspaces'];
  if (!board.writer && github) tabs.push('github');
  // ADR-0125 Amendment C: the owner turns a shared board's Review on or off there, so the tab is there with Review off too.
  if (!board.writer && (review || (board.reviewEnabled && (notices || pickup)))) tabs.push('settings');
  const [selected, setSelected] = useState<ProjectTab>(start);
  const active = tabs.includes(selected) ? selected : 'tasks';
  return (
    <Dialog.Root open onOpenChange={(o) => { if (!o) onClose(); }}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-40 bg-surface-0/70 backdrop-blur-sm" />
        <Dialog.Content aria-describedby={undefined}
          // A dialog opened over the board (Give to an agent) takes Escape; the board never closes under it (dialogStack.ts).
          ref={content} onOpenAutoFocus={(e) => {
            const tab = content.current?.querySelector<HTMLElement>('[role="tab"][aria-selected="true"]');
            if (tab) { e.preventDefault(); tab.focus(); }
          }} onEscapeKeyDown={(e) => { if (belowAnotherDialog(content.current)) e.preventDefault(); }}
          onCloseAutoFocus={(e) => {
            if (navigated.current) {
              e.preventDefault();
            } else if (returnFocus?.isConnected) {
              e.preventDefault();
              returnFocus.focus();
            }
          }}
          onKeyDown={(e) => { if (!e.ctrlKey && !e.metaKey && !e.altKey && e.key.length === 1) e.stopPropagation(); }}
          className="fixed inset-2 z-50 flex flex-col overflow-hidden rounded-l border border-line bg-surface-raised shadow-pop md:inset-x-[3vw] md:inset-y-[4vh]">
          {/* The kit's dialog header: an icon chip, the title, and the icon close used by every other dialog. */}
          <header className="flex flex-none items-center gap-3 border-b border-line px-4 py-3">
            <span aria-hidden className="kit-chip kit-tone-accent"><Icon name="folder" className="size-4" /></span>
            <Dialog.Title dir="auto" className="m-0 min-w-0 flex-1 truncate text-base font-semibold tracking-normal text-ink normal-case">{visible(board.project)}</Dialog.Title>
            {board.writer && <span className="truncate text-xs text-muted" dir="auto">{visible(board.writer.name)}</span>}
            <Dialog.Close className="ide-iconbtn" aria-label={t('diff-close')} title={t('diff-close')}><Icon name="close" /></Dialog.Close>
          </header>
          <div role="tablist" aria-label={t('projects-tabs')} className="flex shrink-0 overflow-x-auto border-b border-edge bg-surface-1" onKeyDown={(e) => {
            const at = tabs.indexOf(active);
            let next: ProjectTab | undefined;
            const rtl = getComputedStyle(e.currentTarget).direction === 'rtl';
            switch (e.key) {
              case 'ArrowLeft': next = tabs[(at + (rtl ? 1 : tabs.length - 1)) % tabs.length]; break;
              case 'ArrowRight': next = tabs[(at + (rtl ? tabs.length - 1 : 1)) % tabs.length]; break;
              case 'Home': next = tabs[0]; break;
              case 'End': next = tabs.at(-1); break;
            }
            if (!next) return;
            e.preventDefault();
            e.stopPropagation();
            setSelected(next);
            content.current?.querySelector<HTMLElement>(`[data-project-tab="${next}"]`)?.focus();
          }}>
            {tabs.map(tab => <button key={tab} type="button" role="tab" id={`${id}-${tab}-tab`} data-project-tab={tab} aria-selected={tab === active}
              aria-controls={`${id}-${tab}-panel`} tabIndex={tab === active ? 0 : -1} className="ide-tab min-w-max! shrink-0" onClick={() => setSelected(tab)}>
              {t(PROJECT_TABS[tab])}
            </button>)}
          </div>
          {tabs.map(tab => <div key={tab} role="tabpanel" id={`${id}-${tab}-panel`} aria-labelledby={`${id}-${tab}-tab`} tabIndex={0} hidden={tab !== active}
            className={tab === active ? 'flex min-h-0 flex-1 flex-col overflow-y-auto' : 'hidden'}>
            {/* ADR-0039 Amendment E: a hub board whose saved copy the hub cannot read; only the owner's window asks. */}
            {tab === 'tasks' && <BoardRecovery board={board} />}
            {tab === 'tasks' && <BoardColumns board={board} onNavigate={() => { navigated.current = true; onClose(); onNavigate?.(); }}
              onOpenFlow={flow ? () => setSelected('flow') : undefined} />}
            {tab === 'team' && tab === active && <ProjectTeam board={board} machines={machines} />}
            {tab === 'flow' && tab === active && <div className="mx-auto grid w-full max-w-4xl content-start gap-4 p-4"><FlowPage board={board} /></div>}
            {tab === 'workspaces' && tab === active && <ProjectWorkspaces board={board} machines={machines} />}
            {tab === 'github' && tab === active && <ProjectGitHub projectId={board.projectId} showDrafts folderNodes={board.folders.map((f) => f.nodeId)} onInvestigated={() => {
              setSelected('tasks');
              content.current?.querySelector<HTMLElement>('[data-project-tab="tasks"]')?.focus();
            }} />}
            {tab === 'settings' && tab === active && <div className="mx-auto grid w-full max-w-3xl content-start gap-4 p-4">
              <BoardReviewSwitch projectId={board.projectId} enabled={!!board.reviewEnabled} />
              {board.reviewEnabled && <BoardNotices projectId={board.projectId} />}
              {board.reviewEnabled && <BoardPickup projectId={board.projectId} />}
            </div>}
          </div>)}
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
