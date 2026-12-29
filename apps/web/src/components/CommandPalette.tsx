import * as Dialog from '@radix-ui/react-dialog';
import { useEffect, useMemo, useRef, useState } from 'react';
import { rank } from '../fuzzy';
import { getLanguage, t } from '../i18n';
import { visible } from '../net/hidden';
import { Icon, type IconName } from './Icon';
import { AgentAvatar, EmptyState } from './kit';
import { PluginMark } from '../plugins/PluginMark';
import { agentKind } from '../model';

/** An agent row's avatar: its colour and its kind as the Agents list and Home take it (t-10482: the whole name made most kinds a
 *  letter, so the same kind looked two ways in the palette). */
export const paletteAgent = (a: { id?: string; accent: string; kind?: string; name: string }): { id?: string; accent: string; kind: string } => ({ accent: a.accent, kind: agentKind(a), ...(a.id ? { id: a.id } : {}) });

export type PaletteGroup = 'go' | 'actions' | 'agents' | 'places' | 'tasks' | 'appearance' | 'plugins';

export interface PaletteItem {
  id: string;
  label: string;
  run: () => void;
  /** Optional words beyond the visible label, and entries that only appear after a query. */
  searchText?: string;
  queryOnly?: boolean;
  /** The heading it is listed under; without one it is an action. */
  group?: PaletteGroup;
  icon?: IconName;
  /** An agent's row leads with the agent's avatar (its colour and kind) instead of an icon. */
  agent?: { id?: string; accent: string; kind: string };
  /** The shortcut that does the same outside the palette, as the keyboard spells it. Only shortcuts that exist. */
  keys?: string;
  /** The same for `aria-keyshortcuts` (`Control+B`), when it is spelled differently from `keys`. */
  ariaKeys?: string;
  /** A plugin's command (ADR-0114 Amendment B): drawn with the window's Plugin marker, so its words never stand alone as the window's. */
  plugin?: { dev: boolean };
  /** It moves the keyboard (CommandDef.movesFocus): run once the palette has closed, instead of the keyboard going back to the opener. */
  movesFocus?: boolean;
}

// The headings in the order an empty query lists them.
export const PALETTE_GROUPS: readonly PaletteGroup[] = ['go', 'agents', 'actions', 'places', 'tasks', 'appearance', 'plugins'];

// The results as the list shows them: in groups, the entries of a group in rank order. With no query the groups come in their fixed order;
// with one, each group sits where its best match ranks. Arrows, Enter and the highlighted row all follow this order, never the raw ranking.
export function groupPalette(results: readonly PaletteItem[], fixedOrder = false): { group: PaletteGroup; items: PaletteItem[] }[] {
  const out = new Map<PaletteGroup, PaletteItem[]>();
  for (const r of results) {
    const g = r.group ?? 'actions';
    const list = out.get(g);
    if (list) list.push(r); else out.set(g, [r]);
  }
  const groups = [...out].map(([group, items]) => ({ group, items }));
  return fixedOrder ? groups.sort((a, b) => PALETTE_GROUPS.indexOf(a.group) - PALETTE_GROUPS.indexOf(b.group)) : groups;
}

const optionId = (id: string) => `palette-${id}`;

// Modal list with a search box. Arrow keys move, Enter runs, Escape closes; focus returns to the opener.
// `more` (t-10886): entries only a query brings up, made for that query (a task by its number), listed before the ranked ones.
export function CommandPalette({ items, more, onClose }: {
  items: readonly PaletteItem[];
  more?: (query: string) => readonly PaletteItem[];
  onClose: (chosen?: PaletteItem) => void;
}) {
  const [query, setQuery] = useState('');
  const [active, setActive] = useState(0);
  const input = useRef<HTMLInputElement>(null);
  const language = getLanguage();
  const groups = useMemo(() => {
    const empty = query.trim() === '';
    const offered = empty ? items.filter((item) => !item.queryOnly) : items;
    const made = empty || !more ? [] : more(query);
    return groupPalette([...made, ...rank(offered, query, (item) =>
      visible(item.searchText ? `${item.label} ${item.searchText}` : item.label), (item) => !!item.searchText)], empty);
  }, [items, more, language, query]);
  const flat = useMemo(() => groups.flatMap((g) => g.items), [groups]);
  const last = Math.max(flat.length - 1, 0);
  const shown = Math.min(active, last);
  const current = flat[shown];
  // The highlighted row stays in view as the arrows move through a long list.
  useEffect(() => { if (current) document.getElementById(optionId(current.id))?.scrollIntoView?.({ block: 'nearest' }); }, [current]);

  // t-6414: the keyboard goes back to what had it when the palette opened (a terminal, a list row), unless what was chosen put it somewhere:
  // Radix's dialog would hand it to its trigger, and the palette has none, so it was left on nothing. A command that moves the keyboard
  // (to the window's notice, a typing bar) cannot while the palette holds it, so it runs as the palette closes, before that hand-back.
  const opener = useRef<Element | null>(typeof document === 'undefined' ? null : document.activeElement);
  const later = useRef<PaletteItem | undefined>(undefined);
  const choose = (item: PaletteItem | undefined) => {
    if (!item) return;
    if (item.movesFocus) later.current = item;
    onClose(item);
    if (!item.movesFocus) item.run();
  };

  let index = 0;
  return (
    <Dialog.Root open onOpenChange={(open) => { if (!open) onClose(); }}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-40 bg-surface-0/70 backdrop-blur-sm" />
        <Dialog.Content
          aria-describedby={undefined}
          onOpenAutoFocus={(e) => { e.preventDefault(); input.current?.focus(); }}
          onCloseAutoFocus={(e) => {
            const item = later.current;
            later.current = undefined;
            item?.run();
            e.preventDefault();
            const back = opener.current;
            if ((!document.activeElement || document.activeElement === document.body) && back instanceof HTMLElement && back.isConnected) back.focus();
          }}
          className="palette"
          onKeyDown={(e) => {
            if (e.key === 'ArrowDown') { e.preventDefault(); setActive(Math.min(shown + 1, last)); }
            else if (e.key === 'ArrowUp') { e.preventDefault(); setActive(Math.max(shown - 1, 0)); }
            else if (e.key === 'Enter' && !e.nativeEvent.isComposing && e.keyCode !== 229) { e.preventDefault(); choose(current); }
          }}
        >
          <Dialog.Title className="sr-only">{t('palette-title')}</Dialog.Title>
          <div className="palette__search">
            <Icon name="search" />
            <input
              ref={input}
              className="palette__input"
              value={query}
              placeholder={t('palette-placeholder')}
              aria-label={t('palette-title')}
              role="combobox"
              aria-expanded="true"
              aria-controls="palette-list"
              aria-activedescendant={current ? optionId(current.id) : undefined}
              onChange={(e) => { setQuery(e.target.value); setActive(0); }}
            />
          </div>
          <div id="palette-list" role="listbox" aria-label={t('palette-title')} className="palette__list" hidden={flat.length === 0}>
            {groups.map((g) => (
              <div key={g.group} role="group" aria-labelledby={`palette-group-${g.group}`} className="palette__group">
                <div id={`palette-group-${g.group}`} role="presentation" className="palette__heading">{t(`palette-group-${g.group}`)}</div>
                {g.items.map((r) => {
                  const i = index++;
                  return (
                    <div key={r.id} id={optionId(r.id)} role="option" aria-selected={i === shown} aria-keyshortcuts={r.ariaKeys ?? r.keys} className="palette__row"
                      onMouseEnter={() => setActive(i)} onClick={() => choose(r)}>
                      {r.agent ? <AgentAvatar agentId={r.agent.id} accent={r.agent.accent} kind={r.agent.kind} /> : <span aria-hidden className="palette__icon"><Icon name={r.icon ?? 'step'} /></span>}
                      <span className="palette__label">{visible(r.label)}</span>
                      {r.plugin && <PluginMark dev={r.plugin.dev} />}
                      {r.keys && <kbd aria-hidden className="ide-kbd">{r.keys}</kbd>}
                    </div>
                  );
                })}
              </div>
            ))}
          </div>
          {flat.length === 0 && <EmptyState icon="search" title={t('palette-empty')} line={t('palette-empty-hint')} />}
          <div className="palette__foot" aria-hidden>
            <span><kbd className="ide-kbd">↑</kbd><kbd className="ide-kbd">↓</kbd>{t('palette-key-move')}</span>
            <span><kbd className="ide-kbd">Enter</kbd>{t('palette-key-open')}</span>
            <span><kbd className="ide-kbd">Esc</kbd>{t('palette-key-close')}</span>
          </div>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
