// The ways into the agent card designs: the Agents list's View menu, one agent's own design, and Settings. The editor is a large part
// of the window's code that few sessions open, so it is loaded when it is opened.
import { createContext, useMemo, type RefObject } from 'react';
import type { Facts } from './CardFace';
import { t } from '../i18n';
import { dialogPart } from './DialogPart';
import * as Dialog from './kit/Dialog';

export interface PreviewSource {
  fleet: readonly Facts['agent'][];
  current?: string;
  factsOf: (a: Facts['agent']) => Facts;
}

const designs = ({ close }: { close: () => void }) => ({ title: t('cards-heading'), close });
const Editor = dialogPart(() => import('./CardThemes').then((m) => ({ default: m.Editor })), designs);
const RowDesign = dialogPart(() => import('./CardThemes').then((m) => ({ default: m.RowDesign })), ({ close }) => ({ title: t('cards-row-design'), close }));

export const OpenCardDesigns = createContext<(() => void) | undefined>(undefined);
export const CardDesignDialog = dialogPart(() => import('./CardThemes').then((m) => ({ default: m.CardDesignDialog })), designs);

export function CardThemes({ designFor, closeDesign, open, onClose, from, ...source }: PreviewSource & {
  designFor?: string; closeDesign: () => void; open: boolean; onClose: () => void; from: RefObject<HTMLElement | null>;
}) {
  // The editor previews a card as wide as the list draws one.
  const width = useMemo(() => (open && from.current?.closest('aside')?.querySelector('[data-agent-row]')?.clientWidth) || 280, [open, from]);
  return <Dialog.Root open={open} onOpenChange={(next) => { if (!next) onClose(); }}>
    {designFor && <RowDesign key={designFor} {...source} current={designFor} close={closeDesign} />}
    {open && <Editor {...source} width={width} close={onClose} />}
  </Dialog.Root>;
}
