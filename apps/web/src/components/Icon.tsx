import { memo } from 'react';
import { LUCIDE } from './iconSet';
import { useIconGlyphs } from './iconSets';

// Line icons for the window (currentColor, decorative: the control that holds one carries the label). By default Lucide (24-unit grid,
// 2-unit stroke; vendored by scripts/vendor-icons.mjs into iconSet.ts, t-3703), or the set a theme names (`chrome.icons`, iconSets.ts: Tabler's
// `rounded` on the same grid and stroke, t-6699). The systems a machine runs are the one exception: Lucide
// draws no system marks, so they keep their own plain outlines (not their makers' logos) on a 16-unit grid, drawn at the same weight.
const SYSTEMS = {
  windows: 'M2.7 3.7l4.6-.7v4.7H2.7zM8.7 2.8l4.6-.7v5.6H8.7zM2.7 8.3h4.6v4.7l-4.6-.7zM8.7 8.3h4.6v5.6l-4.6-.7z',
  apple: 'M10.33 2.67c-.67.07-1.47.53-1.87 1.07-.4.47-.67 1.2-.53 1.87.73 0 1.47-.47 1.87-1 .4-.53.67-1.2.53-1.93zM12.33 11c-.33.73-.53 1.07-.93 1.73-.6.87-1.4 1.93-2.4 1.93-.87 0-1.13-.6-2.33-.6s-1.47.6-2.33.6c-1 0-1.73-1-2.33-1.87C1.07 10.4.93 7.67 1.87 6.33c.67-.93 1.73-1.53 2.73-1.53 1 0 1.67.6 2.53.6.8 0 1.33-.6 2.53-.6.87 0 1.87.47 2.53 1.33-2.2 1.2-1.87 4.4.13 4.87z',
  linux: 'M8 2c-1.47 0-2.33 1.2-2.33 2.8 0 1.07-.4 1.73-1.07 2.67C3.73 8.67 3.33 9.73 3.33 10.87 3.33 12.6 5.33 14 8 14s4.67-1.4 4.67-3.13c0-1.13-.4-2.2-1.27-3.4-.67-.93-1.07-1.6-1.07-2.67C10.33 3.2 9.47 2 8 2zM6.8 5.47h.01M9.2 5.47h.01M7.2 6.8 8 7.33l.8-.53',
  osLinux: 'M8 2c-1.47 0 -2.33 1.2 -2.33 2.8 0 1.07 -0.4 1.73 -1.07 2.67C3.73 8.67 3.33 9.73 3.33 10.87 3.33 12.6 5.33 14 8 14s4.67 -1.4 4.67 -3.13c0 -1.13 -0.4 -2.2 -1.27 -3.4 -0.67 -0.93 -1.07 -1.6 -1.07 -2.67C10.33 3.2 9.47 2 8 2zM6.8 5.47h0.01M9.2 5.47h0.01M7.2 6.8 8 7.33l0.8 -0.53',
  osMac: 'M10.33 2.67c-0.67 0.07 -1.47 0.53 -1.87 1.07 -0.4 0.47 -0.67 1.2 -0.53 1.87 0.73 0 1.47 -0.47 1.87 -1 0.4 -0.53 0.67 -1.2 0.53 -1.93zM12.33 11c-0.33 0.73 -0.53 1.07 -0.93 1.73 -0.6 0.87 -1.4 1.93 -2.4 1.93 -0.87 0 -1.13 -0.6 -2.33 -0.6s-1.47 0.6 -2.33 0.6c-1 0 -1.73 -1 -2.33 -1.87C1.07 10.4 0.93 7.67 1.87 6.33c0.67 -0.93 1.73 -1.53 2.73 -1.53 1 0 1.67 0.6 2.53 0.6 0.8 0 1.33 -0.6 2.53 -0.6 0.87 0 1.87 0.47 2.53 1.33 -2.2 1.2 -1.87 4.4 0.13 4.87z',
  osWindows: 'M2.67 3.67 7.33 3v4.67H2.67zM8.67 2.8l4.67 -0.67v5.53h-4.67zM2.67 8.33h4.67v4.67l-4.67 -0.67zM8.67 8.33h4.67v5.53l-4.67 -0.67z',
} as const;
export type IconName = keyof typeof LUCIDE | keyof typeof SYSTEMS;

const isSystem = (name: IconName): name is keyof typeof SYSTEMS => name in SYSTEMS;

export const Icon = memo(function Icon({ name, className = 'size-4' }: { name: IconName; className?: string }) {
  const glyphs = useIconGlyphs();
  const cls = `${className} flex-none rtl:[&_path]:origin-center`;
  if (isSystem(name)) {
    return <svg viewBox="0 0 16 16" className={cls} fill="none" stroke="currentColor" strokeWidth="1.33" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true"><path d={SYSTEMS[name]} /></svg>;
  }
  return (
    <svg viewBox="0 0 24 24" className={cls} fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      {(glyphs?.[name] ?? LUCIDE[name]).map(([Tag, attrs], i) => <Tag key={i} {...attrs} />)}
    </svg>
  );
});
