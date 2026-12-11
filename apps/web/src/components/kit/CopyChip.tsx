import { writeClipboardText } from '../../net/clipboard';
import { useEffect, useRef, useState } from 'react';
import { t } from '../../i18n';
import { Icon } from '../Icon';
import { Button } from './Button';

// A command or id to copy, shown exactly as it is typed (never translated), in mono, with a Copy button. Where the clipboard is missing
// or refuses (an insecure origin, a denied permission), the text is selected instead and a line says to copy it with the keyboard.
// `oneLine`: a command that must read as typed stays on one line and scrolls sideways in its box on a narrow window (it can take focus,
// so the keyboard scrolls it too).
export function CopyChip({ text, label, oneLine }: { text: string; label?: string; oneLine?: boolean }) {
  const [state, setState] = useState<'copied' | 'selected'>();
  const code = useRef<HTMLElement>(null);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const copyGen = useRef(0);
  useEffect(() => () => { copyGen.current++; clearTimeout(timer.current); }, []);
  useEffect(() => { copyGen.current++; clearTimeout(timer.current); setState(undefined); }, [text]);
  const select = () => {
    const el = code.current;
    const sel = typeof window !== 'undefined' ? window.getSelection() : null;
    if (el && sel) { sel.removeAllRanges(); sel.selectAllChildren(el); }
    clearTimeout(timer.current);
    setState('selected');
  };
  const copy = async () => {
    const gen = ++copyGen.current;
    try {
      await writeClipboardText(text);
      if (copyGen.current !== gen) return;
      setState('copied');
      clearTimeout(timer.current);
      timer.current = setTimeout(() => setState(undefined), 2000);
    } catch { if (copyGen.current === gen) select(); }
  };
  return (
    <div className="kit-copy">
      <div className="kit-copy__box">
        <code ref={code} dir="ltr" className={oneLine ? 'kit-copy__text kit-copy__text--line' : 'kit-copy__text'} tabIndex={oneLine ? 0 : undefined}>{text}</code>
        <Button variant="ghost" size="sm" className="kit-copy__btn" aria-label={label ? `${t('address-copy')} ${label}` : undefined} onClick={() => void copy()}>
          <Icon name={state === 'copied' ? 'check' : 'copy'} className="size-3.5" />{t(state === 'copied' ? 'address-copied' : 'address-copy')}
        </Button>
      </div>
      <span role="status" className={state === 'selected' ? 'kit-copy__note' : 'sr-only'}>{state ? t(state === 'copied' ? 'address-copied' : 'copy-selected') : ''}</span>
    </div>
  );
}
