// The ways into the agent card designs: the button above the Agents list, one agent's own design, and Settings. The editor is a large part
// of the window's code that few sessions open, so it is loaded when it is opened.
import { createContext, lazy, Suspense, useRef, useState, type ComponentProps } from 'react';
import { t } from '../i18n';
import type { Facts } from './CardFace';
import { Icon } from './Icon';
import * as Dialog from './kit/Dialog';

export interface PreviewSource {
  fleet: readonly Facts['agent'][];
  current?: string;
  factsOf: (a: Facts['agent']) => Facts;
}

const Editor = lazy(() => import('./CardThemes').then((m) => ({ default: m.Editor })));
const RowDesign = lazy(() => import('./CardThemes').then((m) => ({ default: m.RowDesign })));
const Standalone = lazy(() => import('./CardThemes').then((m) => ({ default: m.CardDesignDialog })));

export const OpenCardDesigns = createContext<(() => void) | undefined>(undefined);
export const CardDesignDialog = (props: ComponentProps<typeof Standalone>) => <Suspense fallback={null}><Standalone {...props} /></Suspense>;

export function CardThemes({ designFor, closeDesign, ...source }: PreviewSource & { designFor?: string; closeDesign: () => void }) {
  const button = useRef<HTMLButtonElement>(null);
  const [width, setWidth] = useState(0);
  return <Dialog.Root open={width > 0} onOpenChange={open => {
    const row = button.current?.closest('aside')?.querySelector('[data-agent-row]');
    setWidth(open ? row?.clientWidth || 280 : 0);
  }}>
    <Dialog.Trigger asChild><button ref={button} type="button" className="ide-iconbtn flex-none" title={t('cards-open-hint')} aria-label={t('cards-heading')} data-card-themes=""><Icon name="idCard" /></button></Dialog.Trigger>
    <Suspense fallback={null}>
      {designFor && <RowDesign key={designFor} {...source} current={designFor} close={closeDesign} />}
      {width > 0 && <Editor {...source} width={width} close={() => setWidth(0)} />}
    </Suspense>
  </Dialog.Root>;
}
