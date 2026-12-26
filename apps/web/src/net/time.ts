import { getLanguage, oneDecimal, t } from '../i18n';

// Making an Intl formatter costs far more than formatting with it, and the agents list asks for one per row on every render: one
// formatter per language and kind is kept (t-2952, the window at 40 agents).
const formatters = new Map<string, Intl.NumberFormat | Intl.RelativeTimeFormat>();
function relative(lang: string, style: 'long' | 'short'): Intl.RelativeTimeFormat {
  const key = `r\u0000${lang}\u0000${style}`;
  let f = formatters.get(key) as Intl.RelativeTimeFormat | undefined;
  if (!f) formatters.set(key, (f = new Intl.RelativeTimeFormat(lang, { numeric: 'auto', style })));
  return f;
}
function unitFormat(lang: string, unit: string): Intl.NumberFormat {
  const key = `u\u0000${lang}\u0000${unit}`;
  let f = formatters.get(key) as Intl.NumberFormat | undefined;
  if (!f) formatters.set(key, (f = new Intl.NumberFormat(lang, { style: 'unit', unit, unitDisplay: 'short' })));
  return f;
}

/** "12 seconds ago", in the window's language; `short` ("12 sec. ago") for a dense row. */
export function ago(ms: number, now: number, style: 'long' | 'short' = 'long'): string {
  if (!ms) return t('network-never');
  const s = Math.max(0, Math.round((now - ms) / 1000));
  const rtf = relative(getLanguage(), style);
  if (s < 60) return rtf.format(-s, 'second');
  if (s < 3600) return rtf.format(-Math.round(s / 60), 'minute');
  if (s < 86400) return rtf.format(-Math.round(s / 3600), 'hour');
  return rtf.format(-Math.round(s / 86400), 'day');
}

/** "today, 9:33 PM", "yesterday, 9:05 AM", "Nov 12, 2026, 2:20 PM" (in Turkish "bugün, 21:33" and so on): when something last happened, in the window's language. A day, then the time;
 * the year only when it is not this one. `now` is a parameter so the same moment always reads the same way. */
export function when(ms: number, now: number): string {
  const lang = getLanguage();
  const at = new Date(ms);
  const time = new Intl.DateTimeFormat(lang, { hour: 'numeric', minute: '2-digit' }).format(at);
  const midnight = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
  const days = Math.round((midnight(new Date(now)) - midnight(at)) / 86_400_000);
  if (days === 0 || days === 1) return t('when-day-time', { day: new Intl.RelativeTimeFormat(lang, { numeric: 'auto' }).format(-days, 'day'), time });
  const sameYear = at.getFullYear() === new Date(now).getFullYear();
  return new Intl.DateTimeFormat(lang, { day: 'numeric', month: 'short', ...(sameYear ? {} : { year: 'numeric' }), hour: 'numeric', minute: '2-digit' }).format(at);
}

const MARKS = { second: 's', minute: 'min', hour: 'h', day: 'd' } as const;
/** "4 min": a length of time in one unit. English has the short marks; every other language its own short word ("4 dk." in Turkish), as
 *  the browser knows it (t-15535). */
export function inUnit(n: number, unit: keyof typeof MARKS): string {
  const lang = getLanguage();
  return lang === 'en' ? `${n} ${MARKS[unit]}` : unitFormat(lang, unit).format(n);
}

/** "1 h 5 min", "42 s": how long something ran. */
export function duration(ms: number): string {
  const s = Math.max(0, Math.round(ms / 1000));
  if (s < 60) return inUnit(s, 'second');
  if (s < 3600) return `${inUnit(Math.floor(s / 60), 'minute')} ${inUnit(s % 60, 'second')}`;
  return `${inUnit(Math.floor(s / 3600), 'hour')} ${inUnit(Math.floor((s % 3600) / 60), 'minute')}`;
}

/** "4.1 s", "0.6 s", "12 s", "2 min 5 s": a short run keeps one decimal (a step is often a second or two); longer ones use `duration`. */
export function preciseDuration(ms: number): string {
  const v = Math.max(0, ms);
  if (v < 10_000) return getLanguage() === 'en' ? `${oneDecimal(v / 1000)} s` : inUnit(Math.round(v / 100) / 10, 'second');
  return duration(v);
}

/** "12 sec", "5 min", "2 hr", "3 days": how long ago, short enough for the end of a row, in the window's language (the browser's own unit
 *  words). */
export function agoShort(ms: number, now: number): string {
  if (!ms) return t('network-never');
  const s = Math.max(0, Math.round((now - ms) / 1000));
  const [n, unit] = s < 60 ? [s, 'second'] : s < 3600 ? [Math.round(s / 60), 'minute'] : s < 86400 ? [Math.round(s / 3600), 'hour'] : [Math.round(s / 86400), 'day'];
  return unitFormat(getLanguage(), unit).format(n);
}

/** "6 min ago", "15 sec ago": `agoShort` with "ago", as Needs you's "asked 8 min ago" says it (t-4500: Team chat's messages and lists,
 *  where Intl's short style read "6 min. ago" and its long one "4 minutes ago"). */
export function agoWords(ms: number, now: number): string {
  return t('time-ago', { time: agoShort(ms, now) });
}

/** "45 sec", "3 min", "2 hr": how long is left, short enough for the end of a row, in the window's language. The final minute starts
 *  at "60 sec". Seconds and minutes round up (1 min 5 s reads "2 min"); hours round down. Nothing left reads "0 sec". */
export function leftShort(ms: number): string {
  const s = Math.max(0, Math.ceil(ms / 1000));
  const [n, unit] = s <= 60 ? [s, 'second'] : s < 3600 ? [Math.ceil(s / 60), 'minute'] : [Math.floor(s / 3600), 'hour'];
  return unitFormat(getLanguage(), unit).format(n);
}
