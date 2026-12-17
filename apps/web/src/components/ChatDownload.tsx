import { useEffect, useRef, useState } from 'react';
import { t } from '../i18n';
import { chatMarkdown, type HistoryReader } from '../net/chatMarkdown';
import { Button } from './kit';

// A loaded screen can outlive a grant. Show the action only after a scoped history
// read succeeds, and read again on click so a revoked grant cannot save stale data.
export function ChatDownload({ read, version }: { read: HistoryReader; version?: Uint8Array }) {
  const [allowed, setAllowed] = useState<HistoryReader>();
  const [state, setState] = useState<'idle' | 'saving' | 'failed'>('idle');
  const current = useRef<AbortController | null>(null);
  useEffect(() => {
    const controller = new AbortController();
    current.current = controller;
    setAllowed(undefined);
    setState('idle');
    // EarlierChat already loaded this version through the scoped request.
    if (version) setAllowed(() => read);
    else void read(0, new Uint8Array()).then(page => {
      if (!controller.signal.aborted && page.lines.length) setAllowed(() => read);
    }, () => {});
    return () => controller.abort();
  }, [read, version]);

  async function save() {
    const signal = current.current?.signal;
    if (!signal || signal.aborted) return;
    setState('saving');
    try {
      const text = await chatMarkdown(read, signal, version);
      if (signal.aborted) return;
      const link = document.createElement('a');
      const url = URL.createObjectURL(new Blob([text], { type: 'text/markdown;charset=utf-8' }));
      setTimeout(() => URL.revokeObjectURL(url), 1000);
      link.href = url;
      link.download = 'conversation.md';
      link.click();
      setState('idle');
    } catch (error) {
      if (signal.aborted) return;
      if (error instanceof Error && 'code' in error && error.code === 'auth.forbidden') setAllowed(undefined);
      setState('failed');
    }
  }

  return <>
    {allowed === read && <Button size="sm" disabled={state === 'saving'} onClick={save}>
      {t(state === 'saving' ? 'chat-md-saving' : 'chat-md-download')}
    </Button>}
    {state === 'failed' && <span className="text-xs text-muted" role="alert">{t('chat-md-failed')}</span>}
  </>;
}
