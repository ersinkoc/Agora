import { useEffect, useLayoutEffect, useRef, type ReactNode } from 'react';
import { Menu } from '../layout/Menu';
import { LimitChip } from './Quota';
import { t } from '../i18n';
import type { AgentTileModel } from '../model';
import { visible } from '../net/hidden';
import type { MenuItem } from '../layout/Menu';
import { Icon } from './Icon';
import { plainProse } from './boardColumns';
import type { GiveTask } from '../net/give';
import { contextLabel, shortCount } from './sessionChoice';

// The back of an agent's card (docs/ux/agent-cards.md section 3): the card's actions as buttons and the facts that decide whether to act.
// It is opened by the card's More control and holds the same actions as the card's menus, which stay. Focus lands on the first action;
// Escape or Less closes it and gives focus back to More of the same card (the owner does that).
export const backFacts = (a: AgentTileModel): string[] => {
  const ctx = contextLabel(a.session);
  return [
    ...(ctx ? [t(ctx.key, { percent: ctx.percent })] : []),
    ...(a.branch ? [t('agent-back-branch', { name: visible(a.branch) })] : []),
    ...((a.filesChanged ?? 0) > 0 ? [t('changes-files', { count: a.filesChanged ?? 0 })] : []),
    ...(a.tokens ? [t('agent-back-tokens', { count: shortCount(a.tokens) })] : []),
  ];
};

/** `onLess` is Less and Escape (focus goes back to More); `onGone` is the list scrolling the card away and `onDone` an action having run
 *  (focus stays with whatever the action opened: a name field, a question, a dialog). `request` is what a waiting agent asks, as its front says it. */
/** Which buttons take the whole row, so every row is two halves or one whole and none has a hole beside it: a long label does, and so does
 *  a short one that would stand alone in the first column (before a long label, or last). Order stays the tab order. */
export const spans = (items: readonly Pick<MenuItem, 'label'>[]): boolean[] => {
  let column = 0;
  return items.map((item, i) => {
    const long = [...item.label].length > 12;
    const next = items[i + 1];
    const whole = long || (column === 0 && (!next || [...next.label].length > 12));
    column = whole ? 0 : column ^ 1;
    return whole;
  });
};


/** The "Give a task" menu's rows: a task's title is cut in the row, and a cut one is whole in its tooltip and accessible description. */
export function giveMenu(tasks: readonly GiveTask[], pick: (task: GiveTask) => void): MenuItem[] {
  return tasks.map(task => {
    const whole = plainProse(task.title, 256) || t('board-task-untitled');
    const label = plainProse(task.title, 60) || t('board-task-untitled');
    return { label, ...(label !== whole ? { title: whole } : {}), run: () => pick(task) };
  });
}

export function AgentBack({ agent, menu, items, id, request, give, sheet, restoreFocus, onLess, onGone, onDone }: { agent: AgentTileModel; menu?: ReactNode; items: readonly MenuItem[]; id: string; request?: string; give?: readonly MenuItem[]; sheet?: boolean; restoreFocus?: () => boolean; onLess: () => void; onGone: () => void; onDone: () => void }) {
  const box = useRef<HTMLDivElement>(null);
  const gone = useRef(onGone);
  gone.current = onGone;
  const restored = useRef(false);
  useLayoutEffect(() => { restored.current = restoreFocus?.() ?? false; }, [restoreFocus]);
  useEffect(() => { if (!restored.current) box.current?.querySelector<HTMLElement>('[data-back-action]')?.focus(); }, []);
  // A back the list has scrolled out of view closes (docs/ux/agent-cards.md section 3); focus stays where the person put it.
  useEffect(() => {
    const el = box.current;
    if (!el || typeof IntersectionObserver !== 'function') return;
    const watch = new IntersectionObserver(entries => { if (entries.some(e => !e.isIntersecting)) gone.current(); });
    watch.observe(el);
    return () => watch.disconnect();
  }, []);
  const facts = backFacts(agent);
  const actions = items.filter(item => item.run && !item.danger);
  const danger = items.filter(item => item.run && item.danger);
  const press = (item: MenuItem) => { onDone(); item.run?.(); };
  // The same slot for every icon, so labels start at one place; a long label takes the whole row and always has its full name.
  const wide = spans(actions);
  const button = (item: MenuItem, extra = '', whole = false) => <button key={item.label} type="button" data-back-action disabled={item.disabled} title={item.title ?? item.label}
    className={`ide-chip ${extra} ${whole ? 'col-span-2' : ''}`} onClick={() => press(item)}>
    {item.icon ? <Icon name={item.icon} className="size-3.5" /> : <span aria-hidden className="size-3.5 flex-none" />}<span className="min-w-0 truncate">{item.label}</span></button>;
  return <div ref={box} id={id} role="group" aria-label={t('agent-more-for', { name: visible(agent.name) })} data-agent-back={agent.id} className="ide-card-back"
    onKeyDown={e => { if (e.key === 'Escape') { e.stopPropagation(); onLess(); } }}>
    <div className="ide-card-back-head" {...(sheet ? { 'data-sheet-drag': '' } : {})}>
      <span className="min-w-0 flex-1 truncate font-semibold">{visible(agent.name)}</span>
      {menu && <span className="tablet-agent-menu">{menu}</span>}
      {/* On the card, Less turns it back (chevron up); in the phone's bottom sheet, up points away from where it goes: the phone's usual close. */}
      {sheet
        ? <button type="button" className="ide-iconbtn size-6" data-agent-less={agent.id} aria-label={t('agent-sheet-close', { name: visible(agent.name) })} title={t('agent-sheet-close-short')} onClick={onLess}><Icon name="close" className="size-3.5" /></button>
        : <button type="button" className="ide-iconbtn size-6" data-agent-less={agent.id} aria-expanded="true" aria-controls={id}
          aria-label={t('agent-less-for', { name: visible(agent.name) })} title={t('agent-less')} onClick={onLess}><Icon name="chevronDown" className="size-3.5 rotate-180" /></button>}
    </div>
    {(request) && <p className="ide-card-back-request" data-back-request>{request}</p>}
    {!agent.closed && <LimitChip agent={agent} compact />}
    {facts.length > 0 && <ul className="ide-card-back-facts" data-back-facts>{facts.map(fact => <li key={fact}>{fact}</li>)}</ul>}
    <div className="ide-card-back-actions">{actions.map((item, i) => button(item, '', wide[i]))}</div>
    {give && give.length > 0 && <div className="ide-card-back-give" data-back-give>
      <Menu label={t('agent-give-task')} items={[...give]} className="ide-chip w-full justify-start gap-1" align="start"><Icon name="board" className="size-3.5" /><span className="min-w-0 truncate">{t('agent-give-task')}</span><Icon name="chevronDown" className="size-3" /></Menu>
    </div>}
    {danger.length > 0 && <div className="ide-card-back-danger">{danger.map(item => button(item, 'text-danger', true))}</div>}
  </div>;
}
