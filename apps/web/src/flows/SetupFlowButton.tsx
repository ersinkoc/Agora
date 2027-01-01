import { useEffect, useRef, useState } from 'react';
import { Icon } from '../components/Icon';
import { Button } from '../components/kit';
import type { DialogFocusTarget } from '../components/kit/dialogFocus';
import { t } from '../i18n';
import type { FlowSource, ProjectFlow } from './flowSource';

/** Set up a flow… (or Change…, Set up again…) as a button with its dialog, for the owner where this window can enable a flow. */
export function SetupFlowButton({ source, flowKey, current, label, variant = 'secondary', size = 'sm', fallbackFocus }: {
  source: FlowSource; flowKey: string; current?: ProjectFlow; label: string; variant?: 'primary' | 'secondary' | 'ghost'; size?: 'sm' | 'md'; fallbackFocus?: DialogFocusTarget;
}) {
  const opener = useRef<HTMLButtonElement>(null);
  const [Dialog, setDialog] = useState<typeof import('./SetupFlow').SetupFlowDialog>();
  const [loading, setLoading] = useState(false);
  const [failed, setFailed] = useState(false);
  const loadingRef = useRef(false);
  const genRef = useRef(0);

  const isOwner = source.owner(flowKey);
  const lastKnown = source.lastKnown?.(flowKey);

  useEffect(() => {
    genRef.current += 1;
    loadingRef.current = false;
    setLoading(false);
    setFailed(false);
    setDialog(undefined);
    return () => {
      genRef.current += 1;
      loadingRef.current = false;
    };
  }, [flowKey, isOwner]);

  const open = async () => {
    if (loadingRef.current) return;
    loadingRef.current = true;
    const gen = genRef.current;
    setFailed(false);
    setLoading(true);
    try {
      const { SetupFlowDialog } = await import('./SetupFlow');
      if (genRef.current !== gen) return;
      setDialog(() => SetupFlowDialog);
    } catch {
      if (genRef.current !== gen) return;
      setFailed(true);
    } finally {
      if (genRef.current === gen) {
        loadingRef.current = false;
        setLoading(false);
      }
    }
  };
  if (!isOwner) return null;
  return <>
    <Button ref={opener} size={size} variant={variant} data-flow-setup-open="" aria-busy={loading} disabled={loading || !!lastKnown} onClick={() => { if (!source.lastKnown?.(flowKey)) void open(); }}><Icon name={current ? 'pencil' : 'flow'} className="size-3.5" />{label}</Button>
    {failed && <span role="alert" className="text-caption text-danger">{t('flow-setup-failed')}</span>}
    {Dialog && <Dialog source={source} flowKey={flowKey} current={current} returnFocus={() => opener.current} fallbackFocus={fallbackFocus} onClose={() => setDialog(undefined)} />}
  </>;
}
