// t-10886: a task's number written in text (a Team chat message, an agent's reply, a task's details) opens that task on the Board. The
// text is escaped first (`visibleText`, or the caller's), then read for numbers, so a hidden character never hides inside a link; a number
// opens only when the window knows exactly one task by it (in the text's own project when one is named), and stays plain text otherwise.
import { createContext, useContext, type ReactNode } from 'react';
import { t } from '../i18n';
import { visible } from '../net/hidden';
import { visibleText } from '../net/untrustedText';

export interface TaskRefTarget { title: string; open: () => void }
/** The task a number names, for the window's Board; `project` narrows it to that project's board. */
export type TaskRefLookup = (number: string, project?: string) => TaskRefTarget | undefined;
export const TaskRefContext = createContext<TaskRefLookup | undefined>(undefined);

// Up to 20 digits, as the palette reads them (`paletteTasks.ts`): a machine's own board numbers its tasks by time (16 digits).
const NUMBER = /t-\d{1,20}/gi;
// What may not touch a number for it to stand as a word of its own: part of a word, a path or an address (`src/t-12`, `#t-12`,
// `x@t-12`), or a name it begins (`t-12.md`, `t-12_x`, `t-12-old`).
const BEFORE = /[\p{L}\p{N}_\-/\\.:@#?=&~$]/u;
const AFTER = /[\p{L}\p{N}_\-/\\@#$]/u;

/** Whether the number at `text[start, end)` stands as a word of its own, so it may name a task; Team chat's mailbox reads its task chips
 *  by the same rule (t-10952). */
export function standsAsWord(text: string, start: number, end: number): boolean {
  const before = text[start - 1];
  const after = text[end];
  // A dot ends a sentence ("see t-12."), but a dot with more after it begins a file's extension ("t-12.md").
  const dotted = after === '.' && /[\p{L}\p{N}]/u.test(text[end + 1] ?? '');
  return !((before && BEFORE.test(before)) || (after && AFTER.test(after)) || dotted);
}

/** `text` as runs: plain text, and the task numbers standing in it as words (`ref`, lower case). */
export function taskRefPieces(text: string): { text: string; ref?: string }[] {
  const out: { text: string; ref?: string }[] = [];
  let at = 0;
  for (const m of text.matchAll(NUMBER)) {
    const start = m.index;
    const end = start + m[0].length;
    if (!standsAsWord(text, start, end)) continue;
    if (start > at) out.push({ text: text.slice(at, start) });
    out.push({ text: m[0], ref: m[0].toLowerCase() });
    at = end;
  }
  if (at < text.length || out.length === 0) out.push({ text: text.slice(at) });
  return out;
}

/** Text with the task numbers in it as links. `shown` escapes the text as the place shows it (`visibleText` unless given); `onFollow` runs
 *  before the task opens (a reader dialog closes itself). Without the window's Board (`TaskRefContext`), it is the text alone. */
export function TaskRefText({ text, project, shown = visibleText, onFollow }: {
  text: string;
  project?: string;
  shown?: (raw: string) => string;
  onFollow?: () => void;
}): ReactNode {
  const lookup = useContext(TaskRefContext);
  const escaped = shown(text);
  if (!lookup) return escaped;
  const pieces = taskRefPieces(escaped);
  if (!pieces.some((p) => p.ref)) return escaped;
  return pieces.map((p, i) => {
    const target = p.ref ? lookup(p.ref, project) : undefined;
    if (!target) return p.text;
    const label = t('palette-open-task', { id: p.text, title: visibleText(target.title) });
    return <button key={i} type="button" dir="ltr" data-task-ref={p.ref} title={label} aria-label={label}
      className="tap-inline cursor-pointer font-mono text-[0.92em] text-accent underline underline-offset-2 hover:brightness-110"
      onClick={(event) => { event.stopPropagation(); onFollow?.(); target.open(); }}><span>{p.text}</span></button>;
  });
}
