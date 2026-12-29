import { searchFold } from '../searchFold';
import { useCallback, useEffect, useId, useLayoutEffect, useRef, useState, useSyncExternalStore, type KeyboardEvent as ReactKeyboardEvent, type ReactNode } from 'react';
import { createPortal } from 'react-dom';
import { DismissableLayer, DismissableLayerBranch } from '@radix-ui/react-dismissable-layer';
import { FocusScope } from '@radix-ui/react-focus-scope';
import { t } from '../i18n';
import { visible } from '../net/view';
import { placeMenu } from './placement';
import { Icon, type IconName } from '../components/Icon';
import { ariaKey, shownKey, useKeymap } from '../keys/view';
import { PHONE_QUERY } from '../phone/nav';
import { onFontsLoaded } from '../design/fontsLoaded';

export interface MenuItem {
  label: string;
  run?: () => void;
  wrapLabel?: boolean; // The end of a target name can be the only part that tells it apart.
  items?: MenuItem[]; // a submenu, shown in place of this list with a way back
  checked?: boolean;
  toggle?: boolean; // `checked` is an on/off of its own, not the one chosen of its neighbours
  disabled?: boolean;
  divider?: boolean; // a line above this item
  lead?: ReactNode; // a mark before the label (a state)
  hint?: string; // quiet words after the label (the state, in words)
  tile?: ReactNode; // drawn as a tile in a grid with the neighbouring tiles (a picture; the label is its name for tooltip and screen readers)
  // The one menu (t-3977, docs/ux/shell-chrome.md): all optional, so a menu that sets none of them looks as before.
  icon?: IconName; // in a first column, which every row of the list keeps (empty when a row has none) once one row has an icon or a check
  command?: string; // a key-registry id: the key the person has for it now is shown at the right (none when it has none)
  why?: string; // on a disabled row: one short line under the label saying why, also its description
  under?: string; // a quiet second line, also its description
  danger?: boolean; // Delete, Reset, Close: the danger colour, last in its group
  heading?: string; // a muted heading above this row, naming the group it starts
  headingLead?: ReactNode; // a mark before the heading (an agent's state dot, t-5511)
  title?: string; // the row's whole sentence, for a row whose label and hint say it in short: its tooltip and its accessible name (ADR-0196)
  id?: string; // names the row for the list while it is open, for a label that can change meanwhile (a count): without it the label is its name
  pending?: boolean; // the row stands for rows still on their way ("Loading…"): the open list fills in when they come
  hintFirst?: boolean; // the hint is cut short before the label (a long host beside an agent's name, ADR-0196)
}

// The next enabled row, after `from` and round again, whose label starts with `letter` (typed in a menu, as in a native one).
export function nextByLetter(labels: readonly string[], from: number, letter: string): number {
  const want = searchFold(letter);
  for (let step = 1; step <= labels.length; step++) {
    const i = (from + step) % labels.length;
    if (searchFold((labels[i] ?? '').trimStart()).startsWith(want)) return i;
  }
  return -1;
}

// A row's key: its name, and which of its namesakes it is; never its place, or a row that comes above would build every row anew.
const nameOf = (item: MenuItem | undefined) => item?.id ?? item?.label;
const keyOf = (items: readonly MenuItem[], i: number) => `${nameOf(items[i])}\n${items.slice(0, i).filter((x) => nameOf(x) === nameOf(items[i])).length}`;

// While a list is open no row moves under the pointer (t-16942): it keeps the rows and the order it opened with (`first`). A row that
// comes waits for the next opening; one that goes stays, greyed and without effect; what a row says and does is the newest (`now`).
interface Row { key: string; item: MenuItem }
const rowsOf = (items: readonly MenuItem[]): Row[] => items.map((item, i) => ({ key: keyOf(items, i), item }));
// A list that opened with nothing to choose, or with rows still on their way, is not that list yet: it fills in.
const filled = (rows: readonly Row[]) => rows.some((r) => !r.item.disabled) && !rows.some((r) => r.item.pending);
const heldRows = (first: readonly Row[], now: readonly Row[]): MenuItem[] => {
  const live = new Map(now.map((r) => [r.key, r.item]));
  return first.map(({ key, item }) => {
    const x = live.get(key);
    return x ? { ...x, divider: item.divider, heading: item.heading, headingLead: item.headingLead } : { ...item, disabled: true, why: undefined };
  });
};

const underOf = (item: MenuItem) => (item.disabled && item.why) || item.under;

const TILE_COLUMNS = 3;

// On a phone every menu is a sheet from the bottom (t-3977, docs/ux/shell-chrome.md "Phone"): the same rows, 44 px high.
const subscribeSheet = (cb: () => void) => { const m = typeof window !== 'undefined' ? window.matchMedia?.(PHONE_QUERY) : undefined; m?.addEventListener?.('change', cb); return () => m?.removeEventListener?.('change', cb); };
const isSheet = () => typeof window !== 'undefined' && !!window.matchMedia?.(PHONE_QUERY)?.matches;

// The tiles that follow one another from `from`.
const run = (items: MenuItem[], from: number): MenuItem[] => {
  const out: MenuItem[] = [];
  for (let i = from; i < items.length && items[i]?.tile; i++) out.push(items[i] as MenuItem);
  return out;
};

// The list of a menu, drawn in a portal at fixed coordinates beside `anchor` (a button, or the point a context menu was opened at):
// arrows move, Enter or Space chooses, Right or Enter opens a submenu, Left goes back, Escape closes. Submenus replace the list (one
// level visible at a time), which also works on a phone. `onClose(refocus)`: refocus is true when the person closed it by key or by
// choosing, so focus goes back to what opened it.
export function MenuList({ label, root, anchor, align = 'end', tall, inside, onClose }: {
  label: string; root: MenuItem[]; anchor: () => DOMRect | undefined; align?: 'start' | 'end';
  tall?: boolean; // as high as the window lets it, for a list whose last rows nobody would look for below the 24rem
  inside?: (n: Node) => boolean; onClose: (refocus: boolean) => void;
}) {
  const most = tall ? Infinity : 384; // 24rem
  const [trail, setTrail] = useState<Row[]>([]);
  const [hint, setHint] = useState<string | undefined>(); // the name of the tile the pointer or focus is on
  const list = useRef<HTMLDivElement>(null);
  const now = rowsOf(trail.reduce<readonly MenuItem[]>((items, step) => rowsOf(items).find((r) => r.key === step.key)?.item.items ?? [], root));
  // What the list on show opened with, taken again for each level, and until it is filled.
  const level = trail.map((r) => r.key).join('\n\n');
  const [opened, setOpened] = useState<{ level: string; rows: Row[]; seen: string }>();
  const stands = opened?.level === level && filled(opened.rows);
  const seen = JSON.stringify([level, now.map((r) => [r.key, !!r.item.disabled, !!r.item.pending])]);
  if (!stands && opened?.seen !== seen) setOpened({ level, rows: now, seen });
  const page = stands ? heldRows(opened.rows, now) : now.map((r) => r.item);
  const keymap = useKeymap();
  const sheet = useSyncExternalStore(subscribeSheet, isSheet, () => false);
  const ids = useId();
  // The icon column, for the whole list once one row needs it, so the labels line up.
  const iconColumn = page.some((x) => !x.tile && (x.icon || x.checked !== undefined));
  // Placed by the room there is: below the anchor when it fits, above when that has more room, clamped to the visible viewport (above
  // a software keyboard too), with its own scroll when it is taller than the room. In a portal, so no ancestor's overflow clips it.
  const place = useCallback(() => {
    const el = list.current;
    const r = anchor();
    if (!el || !r || sheet) return; // a sheet sits at the bottom by its style
    const vv = window.visualViewport;
    const view = vv ? { left: vv.offsetLeft, top: vv.offsetTop, right: vv.offsetLeft + vv.width, bottom: vv.offsetTop + vv.height } : { left: 0, top: 0, right: window.innerWidth, bottom: window.innerHeight };
    el.style.maxHeight = 'none';
    const natural = { width: el.offsetWidth, height: Math.min(el.scrollHeight + (el.offsetHeight - el.clientHeight), most) };
    const p = placeMenu(r, natural, view, align, getComputedStyle(el).direction === 'rtl');
    el.style.left = `${p.left}px`;
    el.style.top = `${p.top}px`;
    el.style.maxHeight = `${Math.min(p.maxHeight, most)}px`;
  }, [align, anchor, sheet, most]);
  const close = (refocus = true) => { setTrail([]); setHint(undefined); onClose(refocus); };

  useEffect(() => {
    const away = (e: PointerEvent) => { const n = e.target as Node; if (!list.current?.contains(n) && !inside?.(n)) close(false); };
    document.addEventListener('pointerdown', away);
    return () => document.removeEventListener('pointerdown', away);
  }, []); // eslint-disable-line react-hooks/exhaustive-deps
  const depth = useRef(0);
  depth.current = trail.length;
  // t-6385: Escape closes the menu and nothing under it. Taken on the window before any document listener (a dialog's own Escape is one),
  // and from the first paint: a dialog sees the menu's layer only a render after it mounts. Its default prevented, the dialog stays.
  useLayoutEffect(() => {
    const escape = (e: KeyboardEvent) => {
      if (e.key !== 'Escape' || e.defaultPrevented) return;
      e.preventDefault();
      e.stopPropagation();
      if (depth.current) setTrail((cur) => cur.slice(0, -1)); else close(); // in a submenu, back one level
    };
    window.addEventListener('keydown', escape, true);
    return () => window.removeEventListener('keydown', escape, true);
  }, []); // eslint-disable-line react-hooks/exhaustive-deps
  useLayoutEffect(() => { place(); }, [trail, hint, place, page.length]);
  // Resizing, scrolling (outside the list) and the keyboard coming or going move the list with its anchor.
  useEffect(() => {
    const again = (e?: Event) => {
      if (e?.target instanceof Node && list.current?.contains(e.target)) return;
      const r = anchor();
      if (sheet) return; // a sheet stays where it is
      if (!r || r.bottom < 0 || r.top > window.innerHeight) { close(false); return; } // the anchor scrolled out of sight or went away
      place();
    };
    const vv = window.visualViewport;
    window.addEventListener('resize', again);
    document.addEventListener('scroll', again, true);
    vv?.addEventListener('resize', again);
    vv?.addEventListener('scroll', again);
    // A font that arrives late moves the anchor under the list.
    const stopFonts = onFontsLoaded(again);
    return () => { stopFonts(); window.removeEventListener('resize', again); document.removeEventListener('scroll', again, true); vv?.removeEventListener('resize', again); vv?.removeEventListener('scroll', again); };
  }, [place, sheet]); // eslint-disable-line react-hooks/exhaustive-deps
  // The focused row can go (greyed, or away while the list fills in): the list takes the focus then, so the arrows go on from there, and an
  // Enter meant for that row never runs another.
  const held = useRef<HTMLElement | null>(null);
  useLayoutEffect(() => {
    const row = held.current;
    const lost = row && (!row.isConnected || (row as HTMLButtonElement).disabled);
    if (lost && (document.activeElement === document.body || document.activeElement === row)) list.current?.focus({ preventScroll: true });
  });
  // The first item takes focus whenever a list opens.
  useEffect(() => { list.current?.querySelector<HTMLElement>('[role^=menuitem]:not([disabled])')?.focus({ preventScroll: true }); }, [trail]);

  const choose = (item: MenuItem) => {
    if (item.disabled) return;
    if (item.items) { const key = keyOf(page, page.indexOf(item)); setTrail((cur) => [...cur, { key, item }]); return; }
    close();
    item.run?.();
  };
  const onKey = (e: ReactKeyboardEvent<HTMLDivElement>) => {
    const all = [...(list.current?.querySelectorAll<HTMLElement>('[role^=menuitem]:not([disabled])') ?? [])];
    const at = all.indexOf(document.activeElement as HTMLElement);
    const rtl = getComputedStyle(e.currentTarget).direction === 'rtl';
    const back = rtl ? 'ArrowRight' : 'ArrowLeft';
    // On a grid of tiles the arrows walk it by row and column; at its edge Up and Down leave it for the list.
    const tile = (document.activeElement as HTMLElement | null)?.closest<HTMLElement>('[data-tile]');
    if (tile) {
      const tiles = [...(tile.parentElement?.querySelectorAll<HTMLElement>('[data-tile]:not([disabled])') ?? [])];
      const i = tiles.indexOf(tile);
      const step = e.key === 'ArrowRight' ? (rtl ? -1 : 1) : e.key === 'ArrowLeft' ? (rtl ? 1 : -1) : e.key === 'ArrowDown' ? TILE_COLUMNS : e.key === 'ArrowUp' ? -TILE_COLUMNS : 0;
      if (step !== 0 && !(trail.length && Math.abs(step) === 1 && e.key === back)) {
        const target = tiles[i + step];
        if (target) { e.preventDefault(); target.focus(); return; }
        if (Math.abs(step) === 1) { e.preventDefault(); return; } // the row's end: stay
      }
    }
    // With the focus on the list itself, the arrows go on from the row that had it.
    const next = at >= 0 ? at + 1 : Math.max(0, all.findIndex((x) => !!held.current && !!(held.current.compareDocumentPosition(x) & Node.DOCUMENT_POSITION_FOLLOWING) && held.current.isConnected));
    if (e.key === 'ArrowDown') { e.preventDefault(); all[next % all.length]?.focus(); }
    else if (e.key === 'ArrowUp') { e.preventDefault(); all[(next - (at >= 0 ? 2 : 1) + all.length) % all.length]?.focus(); }
    else if (e.key === 'Home') { e.preventDefault(); all[0]?.focus(); }
    else if (e.key === 'End') { e.preventDefault(); all[all.length - 1]?.focus(); }
    else if (e.key === back && trail.length) { e.preventDefault(); setTrail((cur) => cur.slice(0, -1)); }
    else if (e.key === (rtl ? 'ArrowLeft' : 'ArrowRight')) { const item = page[Number((document.activeElement as HTMLElement)?.dataset.index)]; if (item?.items) { e.preventDefault(); choose(item); } }
    // Return from the portal before the browser takes its native forward or backward Tab step.
    else if (e.key === 'Tab') close();
    else if (e.key.length === 1 && e.key.trim() && !e.ctrlKey && !e.metaKey && !e.altKey) {
      const i = nextByLetter(all.map((x) => x.dataset.label ?? ''), at, e.key);
      if (i >= 0) { e.preventDefault(); all[i]?.focus(); }
    }
  };

  const title = visible((trail.length ? trail[trail.length - 1]?.item.label : label) ?? '');
  // t-6385: inside a modal dialog (Radix) the rest of the page takes no pointer and no focus, and a press outside the dialog closes it.
  // The menu is drawn outside the dialog (in a portal, often from the window's one host), so it is a layer of its own above the dialog:
  // its own layer takes the pointer, its branch makes a press or focus in it count as
  // inside the dialog, and its focus scope pauses the dialog's focus trap while it is open. Outside a dialog none of this changes
  // anything: the menu's own press-away and keys (below) still close it.
  const keep = (e: Event) => e.preventDefault();
  // The first row takes the focus once the scope is in place (a render after the list mounts, when a dialog's trap has paused).
  const focusFirst = (e: Event) => { e.preventDefault(); list.current?.querySelector<HTMLElement>('[role^=menuitem]:not([disabled])')?.focus({ preventScroll: true }); };
  return createPortal(<FocusScope asChild onMountAutoFocus={focusFirst} onUnmountAutoFocus={keep}>
    <DismissableLayerBranch style={{ display: 'contents' }}>
    <DismissableLayer style={{ display: 'contents' }} onPointerDownOutside={keep} onFocusOutside={keep}>
    {/* A sheet's dimmed screen: a press on it is outside the list, so it closes the menu as any press outside does. */}
    {sheet && <div data-menu-scrim aria-hidden className="menu-scrim" />}
    <div ref={list} role="menu" aria-label={title} onKeyDown={onKey} onFocus={(e) => { if (e.target !== e.currentTarget) held.current = e.target; }} tabIndex={-1} data-menu-sheet={sheet || undefined}
      style={sheet ? undefined : { position: 'fixed', left: 0, top: 0 }}
      className={sheet ? 'menu-sheet outline-none' : 'z-50 grid outline-none min-w-56 max-w-[min(20rem,calc(100vw-1rem))] gap-px overflow-y-auto overscroll-contain rounded-s border border-line bg-surface-1 p-1 text-[0.8125rem] text-ink shadow-card'}>
      {sheet && <><span aria-hidden className="menu-sheet__grab" /><p data-menu-sheet-title aria-hidden className="menu-sheet__title">{title}</p></>}
      {trail.length > 0 && (
        <button type="button" role="menuitem" className="ide-row gap-1.5 text-muted" onClick={() => setTrail((cur) => cur.slice(0, -1))}>
          <Icon name="chevron" className="size-3 rotate-180 rtl:rotate-0" />{t('layout-menu-back')}
        </button>
      )}
      {page.map((item, i) => item.tile ? (
        // Tiles of one run sit in a three-column grid: the first of a run draws all of them, the rest draw nothing.
        page[i - 1]?.tile ? null : (
          <div key={keyOf(page, i)} className="grid gap-1">
            <div className="grid grid-cols-3 gap-1" data-tiles>
              {run(page, i).map((x, j) => (
                <button key={x.label} type="button" role="menuitemradio" aria-checked={!!x.checked} aria-label={visible(x.label)} title={visible(x.label)} data-index={i + j} data-tile disabled={x.disabled}
                  tabIndex={x.checked || (j === 0 && !run(page, i).some((y) => y.checked)) ? 0 : -1}
                  className="menu-tile" onClick={() => choose(x)} onPointerEnter={() => setHint(x.label)} onPointerLeave={() => setHint(undefined)} onFocus={() => setHint(x.label)} onBlur={() => setHint(undefined)}>
                  {x.tile}
                </button>
              ))}
            </div>
            {/* The name of the tile you are on, or of the chosen one: the pictures alone are not the only way to tell them apart. */}
            <p className="m-0 min-h-4 px-1 text-xs text-muted" aria-hidden>{visible(hint ?? run(page, i).find((x) => x.checked)?.label ?? '')}</p>
          </div>
        )
      ) : (
        // Keep the label within the list whether it wraps or truncates.
        // t-11872: the label, reason, hint and heading are each in a <bdi>, so a name written right to left takes its own direction and
        // cannot reorder the words around it.
        <div key={keyOf(page, i)} className={item.divider ? 'mt-1 min-w-0 border-t border-line pt-1' : 'min-w-0'}>
          {item.heading && <div data-menu-heading role="presentation" className="flex min-w-0 items-center gap-1.5 px-2 pb-0.5 pt-1.5 text-xs font-semibold text-muted">{item.headingLead}<span className="min-w-0 truncate"><bdi>{visible(item.heading)}</bdi></span></div>}
          <button type="button" role={item.checked === undefined ? 'menuitem' : item.toggle ? 'menuitemcheckbox' : 'menuitemradio'} aria-checked={item.checked} aria-haspopup={item.items ? 'menu' : undefined}
            aria-keyshortcuts={item.command ? ariaKey(keymap, item.command) : undefined} aria-describedby={underOf(item) ? `${ids}-${i}-why` : undefined}
            data-index={i} data-label={visible(item.label)} data-danger={item.danger || undefined} disabled={item.disabled}
            title={item.title ? visible(item.title) : undefined} aria-label={item.title ? visible(item.title) : undefined}
            className="ide-row menu-row justify-between" onClick={() => choose(item)}>
            <span className={`flex min-w-0 items-center gap-2${item.hintFirst ? ' max-w-[60%] flex-none' : ''}`}>
              {iconColumn && <span data-menu-icon aria-hidden className="grid size-4 flex-none place-items-center">{item.checked ? <Icon name="check" /> : item.icon && <Icon name={item.icon} />}</span>}
              {item.lead}
              <span className="min-w-0">
                <span className={item.wrapLabel ? 'block wrap-anywhere' : 'block truncate'}><bdi>{visible(item.label)}</bdi></span>
                {underOf(item) && <span id={`${ids}-${i}-why`} className="block text-xs text-muted"><bdi>{visible(underOf(item) ?? '')}</bdi></span>}
              </span>
            </span>
            {(item.hint || item.command || item.items) && <span className={`flex items-center gap-1.5${item.hintFirst ? ' min-w-0' : ' flex-none'}`}>
              {item.hint && <span className={`text-xs text-muted${item.hintFirst ? ' min-w-0 truncate' : ''}`}><bdi>{visible(item.hint)}</bdi></span>}
              {item.command && shownKey(keymap, item.command) && <kbd className="menu-row__key">{shownKey(keymap, item.command)}</kbd>}
              {item.items && <Icon name="chevron" className="size-3 rtl:rotate-180" />}
            </span>}
          </button>
        </div>
      ))}
    </div>
    </DismissableLayer>
    </DismissableLayerBranch>
  </FocusScope>,
    document.body,
  );
}

// A menu button: the list opens below it on a click or Down, and Escape or a choice gives focus back to the button.
export function Menu({ label, items, children, className = 'ide-iconbtn', align = 'end', tall, disabled, onOpen }: { label: string; items: MenuItem[] | (() => MenuItem[]); children: ReactNode; className?: string; align?: 'start' | 'end'; tall?: boolean; disabled?: boolean; onOpen?: () => void }) {
  const [open, setOpen] = useState(false);
  // `onOpen`: the menu was opened, so its rows were seen (More's dot for a new row goes out, ADR-0196).
  const show = () => { setOpen(true); onOpen?.(); };
  const button = useRef<HTMLButtonElement>(null);
  const anchor = useCallback(() => button.current?.getBoundingClientRect(), []);
  const close = (refocus: boolean) => { setOpen(false); if (refocus) button.current?.focus(); };
  return (
    <span className="relative inline-flex max-w-full">
      <button ref={button} type="button" className={className} aria-haspopup="menu" aria-expanded={open} aria-label={visible(label)} title={visible(label)} disabled={disabled}
        onClick={() => (open ? close(true) : show())}
        onKeyDown={(e) => { if (e.key === 'ArrowDown' && !open) { e.preventDefault(); show(); } }}>
        {children}
      </button>
      {open && <MenuList label={label} root={typeof items === 'function' ? items() : items} anchor={anchor} align={align} tall={tall}
        inside={(n) => !!button.current?.contains(n)} onClose={close} />}
    </span>
  );
}
