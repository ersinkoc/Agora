// The window shell's agent list head (t-3977, docs/ux/shell-chrome.md "Second area"): the filter and the project on one row, the project
// a text button that opens the window's own menu instead of the browser's select, and "show agents by" as four short tabs with an
// underline that never cut a word. The old frame keeps its select and its segmented control (Explorer without `embedded`).
import type { KeyboardEvent as ReactKeyboardEvent } from 'react';
import { t } from '../i18n';
import { Menu, type MenuItem } from '../layout/Menu';
import { GROUP_BYS, type GroupBy } from '../net/fleet';
import { visible } from '../net/hidden';
import { GROUP_WORD } from './GroupByControl';
import { Icon } from './Icon';

export type ProjectOption = readonly [string, { name: string; machines: ReadonlySet<string>; agents?: number }];

/** The project picker: All projects, then each project with a check on the chosen one and how many agents run in it, then Add a project
 *  where this window may add one. */
export function projectItems(projects: readonly ProjectOption[], project: string, onProject: (id: string) => void, onAdd?: () => void): MenuItem[] {
  return [
    { label: t('filter-all-projects'), checked: !project, run: () => onProject('') },
    ...projects.map(([id, p], i): MenuItem => ({
      label: visible(p.name) || id, checked: id === project, divider: i === 0, run: () => onProject(id),
      ...(p.agents !== undefined ? { hint: String(p.agents) } : {}),
    })),
    ...(onAdd ? [{ label: t('project-add'), divider: true, run: onAdd }] : []),
  ];
}

export function ProjectPicker({ projects, project, onProject, onAdd }: { projects: readonly ProjectOption[]; project: string; onProject: (id: string) => void; onAdd?: () => void }) {
  const chosen = projects.find(([id]) => id === project)?.[1];
  const name = chosen ? visible(chosen.name) || project : t('filter-all-projects');
  return <Menu label={`${t('filter-project')}: ${name}`} items={() => projectItems(projects, project, onProject, onAdd)} align="end"
    className="agent-list-head__project kit-btn kit-btn--sm">
    {/* S5 (ADR-0024 Amendment B): with every project shown the picker is its icon, so the filter beside it keeps room to type; a chosen
        project shows its name. The menu's label says the choice either way. */}
    <Icon name="folder" className="size-3.5 flex-none" /><span className={`min-w-0 truncate${chosen ? '' : ' hidden'}`} data-project-picked>{name}</span><Icon name="chevronDown" className="size-3.5 flex-none" />
  </Menu>;
}

/** "Show agents by": a tab list, one tab stop, the arrow keys (and Home, End) move and choose; the chosen one has the accent underline. */
export function GroupTabs({ by, onChange }: { by: GroupBy; onChange: (by: GroupBy) => void }) {
  const key = (e: ReactKeyboardEvent<HTMLElement>) => {
    const i = GROUP_BYS.indexOf(by);
    const rtl = getComputedStyle(e.currentTarget).direction === 'rtl';
    const step = { ArrowRight: rtl ? -1 : 1, ArrowLeft: rtl ? 1 : -1 }[e.key];
    const next = step !== undefined ? GROUP_BYS[(i + step + GROUP_BYS.length) % GROUP_BYS.length] : e.key === 'Home' ? GROUP_BYS[0] : e.key === 'End' ? GROUP_BYS[GROUP_BYS.length - 1] : undefined;
    if (!next) return;
    e.preventDefault();
    onChange(next);
    (e.currentTarget.parentElement?.querySelector<HTMLElement>(`[data-group-tab="${next}"]`))?.focus();
  };
  return <div role="tablist" aria-label={t('shell-group-label')} className="agent-list-head__tabs">
    {GROUP_BYS.map((g) => <button key={g} type="button" role="tab" data-group-tab={g} aria-selected={g === by} tabIndex={g === by ? 0 : -1}
      onClick={() => onChange(g)} onKeyDown={key}>{t(GROUP_WORD[g])}</button>)}
  </div>;
}
