import { getLanguage, t } from '../../i18n';

const whole = (n: number) => Number.isFinite(n) ? Math.max(0, Math.floor(n)) : 0;

/** Capacity in percent. Reaching the limit need not mean that work has stopped. */
export function Meter({ label, percent, stopped = false }: { label: string; percent: number; stopped?: boolean }) {
  const value = Math.min(100, whole(percent));
  const amount = new Intl.NumberFormat(getLanguage(), { style: 'percent' }).format(value / 100);
  const number = stopped ? `${amount} · ${t('tool-status-stopped')}` : amount;
  return <span className="kit-meter" role="meter" aria-label={label} aria-valuenow={value} aria-valuemin={0} aria-valuemax={100} aria-valuetext={number}>
    <span>{label}</span>
    <span className="kit-meter__track"><span className="kit-meter__fill" data-level={stopped ? 'stopped' : value >= 80 ? 'high' : undefined} style={{ width: `${value}%` }} /></span>
    <b>{number}</b>
  </span>;
}

/** Counts, not percentages. Keep large totals readable without drawing thousands of ticks. */
export function Segments({ label, done, total }: { label: string; done: number; total: number }) {
  const count = whole(total);
  const value = Math.min(count, whole(done));
  const number = `${value}/${count}`;
  return <span className="kit-meter" role="progressbar" aria-label={label} aria-valuemin={0} aria-valuemax={count} aria-valuenow={value} aria-valuetext={number}>
    <span>{label}</span>
    <span className="kit-segments">{count > 32
      ? <span className="kit-meter__track"><span data-done="" style={{ width: `${100 * value / count}%` }} /></span>
      : Array.from({ length: count }, (_, i) => <span key={i} data-done={i < value || undefined} />)}</span>
    <b dir="ltr">{number}</b>
  </span>;
}

/** `mark`: the bars alone; the word is the tooltip and is read out. */
export function Priority({ level, mark }: { level: 0 | 1 | 2 | 3 | 4; mark?: boolean }) {
  const word = t(`board-priority-${level}`);
  return <span className="inline-flex items-center gap-1.5">
    <span className="kit-priority" title={word} aria-hidden data-level={level}>
      {level === 4 ? '!' : [1, 2, 3].map(n => <span key={n} data-filled={n <= level || undefined} />)}
    </span>
    {mark ? <span className="sr-only">{word}</span> : word}
  </span>;
}
