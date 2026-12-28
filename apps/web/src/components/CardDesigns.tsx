// The ways into the agent card designs: the Agents list's View menu, one agent's own design, and Settings. The editor is a large part
// of the window's code that few sessions open, so it is loaded when it is opened.
import { createContext, lazy, Suspense, useMemo, type ComponentProps, type RefObject } from 'react';
import type { Facts } from './CardFace';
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

export function CardThemes({ designFor, closeDesign, open, onClose, from, ...source }: PreviewSource & {
  designFor?: string; closeDesign: () => void; open: boolean; onClose: () => void; from: RefObject<HTMLElement | null>;
}) {
  // The editor previews a card as wide as the list draws one.
  const width = useMemo(() => (open && from.current?.closest('aside')?.querySelector('[data-agent-row]')?.clientWidth) || 280, [open, from]);
  return <Dialog.Root open={open} onOpenChange={(next) => { if (!next) onClose(); }}>
    <Suspense fallback={null}>
      {designFor && <RowDesign key={designFor} {...source} current={designFor} close={closeDesign} />}
      {open && <Editor {...source} width={width} close={onClose} />}
    </Suspense>
  </Dialog.Root>;
}
