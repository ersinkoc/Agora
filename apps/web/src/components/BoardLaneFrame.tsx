// t-11729: a board lane's own frame controls. Its edge widens or narrows it (a drag, or the arrow keys on the focused edge), and a folded
// lane is a slim strip with its name and count that unfolds on a press. Both are remembered per board (`boardColumnPrefs.ts`).
import { useRef, type CSSProperties, type KeyboardEvent, type PointerEvent, type ReactNode } from 'react';
import { t } from '../i18n';
import { Icon, type IconName } from './Icon';
import { LANE_MAX_REM, LANE_MIN_REM, LANE_REM, LANE_STEP_PX, clampLaneWidth } from './boardColumnPrefs';

const rem = (): number => (typeof document === 'undefined' ? 16 : parseFloat(getComputedStyle(document.documentElement).fontSize) || 16);

/** A lane's flex: its own width when the person set one; else 15rem that may grow to 28rem to fill a wide board; a fold is a strip. */
export function laneStyle(folded: boolean, width: number | undefined): CSSProperties {
  if (folded) return { flex: '0 0 2.75rem', width: '2.75rem' };
  if (width !== undefined) return { flex: `0 0 ${width}px`, width };
  return { flex: `1 0 ${LANE_REM}rem`, maxWidth: '28rem' };
}

/** The lane's inline-end edge: drag it, or focus it and use the arrow keys (Home and End for the least and most, Enter for the default). */
export function LaneEdge({ name, width, onWidth }: { name: string; width: number | undefined; onWidth: (px: number | undefined) => void }) {
  const self = useRef<HTMLDivElement>(null);
  const lane = () => self.current?.closest<HTMLElement>('[data-lane-frame]') ?? undefined;
  const now = () => Math.round(width ?? lane()?.getBoundingClientRect().width ?? LANE_REM * rem());
  const set = (px: number | undefined) => onWidth(px === undefined ? undefined : clampLaneWidth(px, rem()));
  const down = (event: PointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    const el = lane();
    if (!el) return;
    event.preventDefault();
    event.stopPropagation();
    const handle = event.currentTarget;
    handle.setPointerCapture?.(event.pointerId);
    const from = event.clientX;
    const start = el.getBoundingClientRect().width;
    const sign = getComputedStyle(el).direction === 'rtl' ? -1 : 1;
    const size = rem();
    let last = start;
    // The lane follows the pointer directly, and the width is kept once it is let go: no save for every pixel.
    const move = (e: globalThis.PointerEvent) => {
      last = clampLaneWidth(start + sign * (e.clientX - from), size);
      el.style.flex = `0 0 ${last}px`;
      el.style.width = `${last}px`;
      el.style.maxWidth = 'none';
    };
    const up = () => {
      handle.removeEventListener('pointermove', move);
      handle.removeEventListener('pointerup', up);
      handle.removeEventListener('pointercancel', up);
      if (Math.abs(last - start) >= 1) onWidth(last);
    };
    handle.addEventListener('pointermove', move);
    handle.addEventListener('pointerup', up);
    handle.addEventListener('pointercancel', up);
  };
  const key = (event: KeyboardEvent<HTMLDivElement>) => {
    const rtl = lane() ? getComputedStyle(lane()!).direction === 'rtl' : false;
    const wider = rtl ? 'ArrowLeft' : 'ArrowRight';
    const narrower = rtl ? 'ArrowRight' : 'ArrowLeft';
    let next: number | undefined | null = null;
    if (event.key === wider) next = now() + LANE_STEP_PX;
    else if (event.key === narrower) next = now() - LANE_STEP_PX;
    else if (event.key === 'Home') next = LANE_MIN_REM * rem();
    else if (event.key === 'End') next = LANE_MAX_REM * rem();
    else if (event.key === 'Enter') next = undefined;
    if (next === null) return;
    event.preventDefault();
    set(next);
  };
  const size = rem();
  return <div ref={self} role="separator" aria-orientation="vertical" tabIndex={0} data-lane-edge=""
    aria-label={t('board-lane-width', { name })} title={t('board-lane-width-hint')}
    aria-valuemin={Math.round(LANE_MIN_REM * size)} aria-valuemax={Math.round(LANE_MAX_REM * size)} aria-valuenow={now()}
    className="board-lane-edge" onPointerDown={down} onKeyDown={key} onDoubleClick={() => set(undefined)} />;
}

/** The fold control in a lane's head. */
export function LaneFold({ name, onFold }: { name: string; onFold: () => void }) {
  const label = t('board-lane-fold', { name });
  return <button type="button" className="ide-iconbtn pointer-coarse:size-11" data-lane-fold="" aria-label={label} title={label} onClick={onFold}>
    <Icon name="chevron" className="size-4 rotate-180 rtl:rotate-0" />
  </button>;
}

/** A folded lane: the whole strip unfolds it, and its name and count stay readable (written downwards). Its accessible name is what it
 *  shows, the name then the count (the count is drawn first), and the tooltip says what a press does; `aria-expanded` says it is folded. */
export function FoldedLane({ name, count, icon, tone, onUnfold, extra }: { name: string; count: number; icon: IconName; tone: string; onUnfold: () => void; extra?: ReactNode }) {
  return <button type="button" className={`board-lane-strip kit-tone-${tone}`} data-lane-unfold="" aria-expanded={false}
    title={t('board-lane-unfold', { name, count })} onClick={onUnfold}>
    <span aria-hidden className="kit-chip size-6!"><Icon name={icon} className="size-3.5" /></span>
    <span className="board-lane-strip__name" dir="auto">{name}</span>{' '}
    <span className="board-lane-strip__count tabular-nums">{count}</span>
    <Icon name="chevron" className="board-lane-strip__open size-4 rtl:rotate-180" />
    {extra}
  </button>;
}
