// A choice from a list in the start window (a machine, a model, an account): a field that says the chosen one and opens the list under it, or over it
// when there is more room there. The list is drawn in the dialog itself, above its columns, so a column's edge never cuts it. The focus stays
// on the field (a select-only combobox): the arrows, Home, End and a typed letter move, Enter or Space takes, Escape closes only the list.
import { useEffect, useId, useLayoutEffect, useRef, useState, type CSSProperties, type KeyboardEvent } from 'react';
import { createPortal } from 'react-dom';
import { Icon, type IconName } from './Icon';
import { foldName } from './startPins';

export interface PickerItem { value: string; label: string; note?: string; icon?: IconName }
const GAP = 4, MOST = 288, EDGE = 12;

export function StartPicker({ items, value, onChange, label, disabled, wrapLabel }: { wrapLabel?: boolean; items: readonly PickerItem[]; value: string; onChange: (value: string) => void; label: string; disabled?: boolean }) {
  const id = useId();
  const field = useRef<HTMLButtonElement>(null);
  const list = useRef<HTMLUListElement>(null);
  const [place, setPlace] = useState<{ host: HTMLElement; style: CSSProperties }>();
  const [at, setAt] = useState(0);
  const labelClass = wrapLabel ? 'min-w-0 flex-1 py-1 wrap-anywhere' : 'min-w-0 flex-1 truncate';
  const chosen = items.find((i) => i.value === value) ?? items[0];
  const open = () => {
    const host = field.current?.closest<HTMLElement>('[role=dialog]') ?? document.body;
    if (!field.current || disabled) return;
    const f = field.current.getBoundingClientRect(), h = host.getBoundingClientRect();
    setPlace({ host, style: { left: f.left - h.left - host.clientLeft, width: f.width, maxHeight: MOST } });
    setAt(Math.max(0, items.findIndex((i) => i.value === chosen?.value)));
  };
  const close = () => setPlace(undefined);
  const take = (i: number) => { const item = items[i]; if (item) onChange(item.value); close(); };
  useEffect(() => {
    if (!place) return;
    // Close when the picker can move. A neighboring input can scroll its text as it loses focus.
    const away = (e: Event) => { if (!(e.target instanceof Node) || e.target.contains(field.current)) setPlace(undefined); };
    window.addEventListener('scroll', away, true);
    window.addEventListener('resize', away);
    return () => { window.removeEventListener('scroll', away, true); window.removeEventListener('resize', away); };
  }, [place]);
  // Measure at the field's width before the first paint. A wrapped name can take several lines.
  useLayoutEffect(() => {
    const menu = list.current;
    if (!place || !field.current || !menu) return;
    const { host } = place;
    const f = field.current.getBoundingClientRect(), h = host.getBoundingClientRect();
    const under = h.bottom - f.bottom - GAP - EDGE, over = f.top - h.top - GAP - EDGE;
    const wants = Math.min(MOST, menu.scrollHeight + menu.offsetHeight - menu.clientHeight);
    const up = under < wants && over > under;
    // The absolute box starts at the dialog's padding edge.
    menu.style.maxHeight = Math.max(96, Math.min(MOST, up ? over : under)) + 'px';
    menu.style.bottom = up ? (h.bottom - f.top + GAP - host.clientTop) + 'px' : '';
    menu.style.top = up ? '' : (f.bottom - h.top + GAP - host.clientTop) + 'px';
  }, [place]);
  useLayoutEffect(() => { if (place) list.current?.children[at]?.scrollIntoView?.({ block: 'nearest' }); }, [place, at]);
  const onKey = (e: KeyboardEvent) => {
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    if (!place) {
      if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
      open();
    } else if (e.key === 'ArrowDown') setAt(Math.min(at + 1, items.length - 1));
    else if (e.key === 'ArrowUp') setAt(Math.max(at - 1, 0));
    else if (e.key === 'Home') setAt(0);
    else if (e.key === 'End') setAt(items.length - 1);
    else if (e.key === 'Enter' || e.key === ' ') take(at);
    else if (e.key === 'Escape') close();
    else if (e.key.length === 1) {
      const next = [...items.keys()].map((i) => (at + 1 + i) % items.length).find((i) => foldName(items[i]!.label).startsWith(foldName(e.key)));
      if (next !== undefined) setAt(next);
    } else return;
    e.preventDefault();
  };
  return <>
    <button ref={field} type="button" role="combobox" aria-haspopup="listbox" aria-expanded={!!place} aria-controls={place ? id : undefined} aria-activedescendant={place ? `${id}-${at}` : undefined}
      aria-label={label} data-start-picker={place ? 'open' : ''} data-value={value} disabled={disabled} className="start-picker @max-[16.5rem]/start-col:flex-wrap @max-[16.5rem]/start-col:gap-y-0 @max-[16.5rem]/start-col:py-1" onClick={() => (place ? close() : open())} onBlur={close} onKeyDown={onKey}>
      {chosen?.icon && <Icon name={chosen.icon} className="size-4 flex-none text-muted" />}
      <span className={labelClass}>{chosen?.label}</span>
      {chosen?.note && <span className="flex-none text-caption text-muted @max-[16.5rem]/start-col:order-1 @max-[16.5rem]/start-col:basis-full @max-[16.5rem]/start-col:ps-6">{chosen.note}</span>}
      <Icon name="chevronDown" className="size-4 flex-none text-muted" />
    </button>
    {place && createPortal(<ul ref={list} id={id} role="listbox" aria-label={label} className="start-picker__list @container/picker" style={place.style} onMouseDown={(e) => e.preventDefault()}>
      {/* With large text a note takes the line under its name, so the name keeps its words. */}
      {items.map((item, i) => <li className="@max-[16.5rem]/picker:flex-wrap @max-[16.5rem]/picker:gap-y-0 @max-[16.5rem]/picker:py-1" key={item.value} id={`${id}-${i}`} role="option" aria-selected={item.value === value} data-at={i === at ? '' : undefined} data-value={item.value} onMouseEnter={() => setAt(i)} onClick={() => take(i)}>
        {item.icon && <Icon name={item.icon} className="size-4 flex-none text-muted" />}
        <span className={labelClass}>{item.label}</span>
        {item.note && <span className="flex-none text-caption text-muted @max-[16.5rem]/picker:order-1 @max-[16.5rem]/picker:basis-full @max-[16.5rem]/picker:ps-6">{item.note}</span>}
        <Icon name="check" className={`size-4 flex-none text-accent ${item.value === value ? '' : 'invisible'}`} />
      </li>)}
    </ul>, place.host)}
  </>;
}
