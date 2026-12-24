// An agent pane's header chips in the room its row leaves them (t-2935). The chips that do not fit are not drawn over the agent's state
// or cut in half: the least needed leave first and one "+N" menu names them, so the state, the pane's tools and the chips that stay are
// always read whole. Which leave is decided from measured widths only (`chipsToCut`); a chip that left is still laid out, invisible and
// out of the row's flow, so its width is known when the row grows again. It is laid out at its own width (`w-max`): an absolute box is
// otherwise no wider than the row, so a chip wider than the row measured as fitting once cut, came back, and was cut again, forever
// (React #185 in a narrow pane, t-3703 S5).
import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react';
import { t } from '../i18n';
import { visible } from '../net/view';
import { onFontsLoaded } from '../design/fontsLoaded';
import { Menu, type MenuItem } from './Menu';

export interface ChipSlot { key: string; node: ReactNode }

/** The chips to leave out so the rest fit `room` px: none when all fit; else the first of `cutFirst` that are drawn, one by one, until
 *  the ones left and the "+N" chip (`more` px wide) fit. `gap` is the row's gap between two chips. A chip not named in `cutFirst` never
 *  leaves. */
export function chipsToCut(widths: readonly { key: string; width: number }[], cutFirst: readonly string[], room: number, gap: number, more: number): Set<string> {
  const drawn = widths.filter((w) => w.width > 0);
  const span = (ws: readonly { width: number }[], extra: number) =>
    ws.reduce((sum, w) => sum + w.width, 0) + extra + gap * Math.max(0, ws.length + (extra > 0 ? 1 : 0) - 1);
  const cut = new Set<string>();
  if (span(drawn, 0) <= room) return cut;
  for (const key of cutFirst) {
    if (!drawn.some((w) => w.key === key)) continue;
    cut.add(key);
    if (span(drawn.filter((w) => !cut.has(w.key)), more) <= room) break;
  }
  return cut;
}

/** The chips in their order; those in `cutFirst` leave the row, first named first, when the row has no room for them. */
export function ChipStrip({ slots, cutFirst }: { slots: readonly ChipSlot[]; cutFirst: readonly string[] }) {
  const strip = useRef<HTMLDivElement>(null);
  const moreRef = useRef<HTMLSpanElement>(null);
  const [cut, setCut] = useState<ReadonlySet<string>>(new Set());
  // Measured after every render (a chip appears, leaves or changes its words: a few elements, read only), and again whenever the row
  // itself is resized.
  const measure = useRef(() => {});
  measure.current = () => {
    const el = strip.current;
    if (!el) return;
    const widths = [...el.querySelectorAll<HTMLElement>(':scope > [data-chip-slot]')].map((s) => ({ key: s.dataset.chipSlot ?? '', width: s.firstElementChild ? s.offsetWidth : 0 }));
    const gap = parseFloat(getComputedStyle(el).columnGap) || 0;
    const next = chipsToCut(widths, cutFirst, el.clientWidth, gap, moreRef.current?.offsetWidth ?? 0);
    setCut((cur) => (cur.size === next.size && [...next].every((k) => cur.has(k)) ? cur : next));
  };
  useLayoutEffect(() => measure.current());
  useEffect(() => {
    const el = strip.current;
    if (!el || typeof ResizeObserver === 'undefined') return;
    const ro = new ResizeObserver(() => measure.current());
    ro.observe(el);
    // A font that arrives late changes the chips, not the row's own box.
    const stopFonts = onFontsLoaded(() => measure.current());
    return () => { stopFonts(); ro.disconnect(); };
  }, []);
  // The menu names each chip that left by its own words, and runs a chip that is a button (Team chat for the unread chip).
  const items = (): MenuItem[] => [...(strip.current?.querySelectorAll<HTMLElement>(':scope > [data-chip-cut] > *') ?? [])].map((chip) => ({
    label: visible(chip.textContent?.trim() || chip.getAttribute('aria-label') || ''),
    ...(chip instanceof HTMLButtonElement ? { run: () => chip.click() } : {}),
  }));
  const shown = slots.filter((s) => cut.has(s.key)).length;
  return (
    <div ref={strip} className="relative flex min-w-0 flex-1 basis-0 items-center gap-1.5 overflow-hidden" data-chip-strip>
      {slots.map((s) => (
        <span key={s.key} data-chip-slot={s.key} data-chip-cut={cut.has(s.key) || undefined} aria-hidden={cut.has(s.key) || undefined}
          className={`flex flex-none items-center empty:hidden ${cut.has(s.key) ? 'invisible absolute start-0 top-0 w-max' : ''}`}>
          {s.node}
        </span>
      ))}
      {/* Always laid out, so its width is known before it is needed; shown only while chips are left out. */}
      <span ref={moreRef} className={`flex flex-none items-center ${shown ? '' : 'invisible absolute start-0 top-0 w-max'}`} aria-hidden={shown ? undefined : true} data-chip-more={shown || undefined}>
        <Menu label={t('pane-more-chips', { count: Math.max(shown, 1) })} items={items} align="start" className="ide-chip hover:text-ink">
          <span aria-hidden>{t('pane-more-chips-short', { count: Math.max(shown, 1) })}</span>
        </Menu>
      </span>
    </div>
  );
}
