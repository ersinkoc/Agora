// t-10886: a task's number (its id on the board, "t-6641"), as agents, reports and messages name it: quiet, in mono, and a click copies
// it. A card's own click (select, choose) never fires from it.
import { useEffect, useRef, useState } from 'react';
import { t } from '../i18n';
import { copyOrSay } from '../net/copyRefused';
import { visible } from '../net/hidden';
import { Icon } from './Icon';

/** The number a card shows: a task the board has recorded, never a card the window holds before its board answers (`local:`). */
export function taskNumberOf(taskId: string | undefined): string | undefined {
  return taskId && !taskId.startsWith('local:') ? taskId : undefined;
}

export function TaskNumber({ id, className = '' }: { id: string; className?: string }) {
  const [copied, setCopied] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const gen = useRef(0);
  useEffect(() => () => { gen.current++; clearTimeout(timer.current); }, []);
  useEffect(() => { gen.current++; clearTimeout(timer.current); setCopied(false); }, [id]);
  const shown = visible(id);
  const label = t(copied ? 'task-number-copied' : 'task-number-copy', { id: shown });
  return <button type="button" dir="ltr" data-task-number={id} aria-label={label} title={label}
    className={`inline-flex shrink-0 items-center gap-1 rounded-xs font-mono text-caption text-muted tabular-nums hover:text-strong pointer-coarse:min-h-11 pointer-coarse:min-w-11 pointer-coarse:justify-center ${className}`}
    onClick={event => {
      event.stopPropagation();
      const mine = ++gen.current;
      void copyOrSay(id).then(ok => {
        if (!ok || gen.current !== mine) return;
        setCopied(true);
        clearTimeout(timer.current);
        timer.current = setTimeout(() => setCopied(false), 1500);
      });
    }}>
    {copied && <Icon name="check" className="size-3" />}{shown}
  </button>;
}
