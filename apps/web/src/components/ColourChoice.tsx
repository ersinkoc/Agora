import { useSyncExternalStore } from 'react';
import { t } from '../i18n';
import { MACHINE_COLOURS, swatchColour, type MachineColour } from '../net/machineColour';
import { isCustom, type Custom } from '../themes/custom';
import type { MenuItem } from '../layout/Menu';
import { dialogPart } from './DialogPart';
import { Icon } from './Icon';

// Choosing a colour for a machine, a project, a kind of agent or a state (ADR-0113, the amendment of 2026-12-26): the four named ones, a
// custom one, and back to the automatic one. A row of swatches and a project's menu ask in the same dialog.
const Dialog = dialogPart(() => import('./ColourDialog'), ({ label, close }) => ({ title: label, close }));

export interface ColourAsk { label: string; from?: Custom; choose: (c: Custom) => void }
let asked: ColourAsk | undefined;
const listeners = new Set<() => void>();
export function askColour(next: ColourAsk | undefined): void { asked = next; for (const l of listeners) l(); }

/** The one dialog for a custom colour, drawn once by the app: a menu that asked is gone by then. */
export function ColourDialogHost() {
  const ask = useSyncExternalStore((l) => { listeners.add(l); return () => { listeners.delete(l); }; }, () => asked, () => asked);
  return ask ? <Dialog {...ask} close={() => askColour(undefined)} /> : null;
}

interface Choice {
  label: string;
  /** What shows now, and whether a person chose it. */
  colour?: MachineColour; chosen: boolean;
  /** None: the automatic colour again. */
  choose: (c: MachineColour | undefined) => void;
}
const custom = ({ label, colour, choose }: Choice) => askColour({ label, from: isCustom(colour) ? colour : undefined, choose });

/** The swatches as a radio group's buttons; the label and its frame are the caller's. */
export function ColourSwatches(p: Choice) {
  const { colour, choose } = p;
  const own = isCustom(colour) ? colour : undefined;
  return <>
    {MACHINE_COLOURS.map((c) => (
      <button key={c} type="button" role="radio" aria-checked={c === colour} title={t(`theme-agent-colour-${c}`)} aria-label={t(`theme-agent-colour-${c}`)}
        className="machine-colour__swatch" data-colour={c} onClick={() => choose(c)}>
        <span aria-hidden style={{ background: swatchColour(c) }} />
      </button>
    ))}
    <button type="button" role="radio" aria-checked={!!own} title={t('colour-custom')} aria-label={t('colour-custom')} aria-haspopup="dialog"
      className="machine-colour__swatch" data-colour="custom" onClick={() => custom(p)}>
      {own ? <span aria-hidden style={{ background: own }} /> : <Icon name="palette" className="size-4" />}
    </button>
    {p.chosen && <button type="button" className="machine-colour__swatch text-muted" data-colour="auto" title={t('colour-auto')} aria-label={t('colour-auto')}
      onClick={() => choose(undefined)}><Icon name="close" className="size-3.5" /></button>}
  </>;
}

/** The same choice as the items of a menu, the current colour ticked. */
export function colourItems(p: Choice): MenuItem[] {
  const lead = (c: MachineColour) => <span aria-hidden className="project-colour__swatch" data-colour={c} style={{ background: swatchColour(c) }} />;
  const own = isCustom(p.colour) ? p.colour : undefined;
  return [
    ...MACHINE_COLOURS.map((c): MenuItem => ({ label: t(`theme-agent-colour-${c}`), checked: c === p.colour, run: () => p.choose(c), lead: lead(c) })),
    { label: t('colour-custom'), checked: !!own, run: () => custom(p), lead: own ? lead(own) : <Icon name="palette" className="size-3" /> },
    ...(p.chosen ? [{ label: t('colour-auto'), divider: true, run: () => p.choose(undefined) }] : []),
  ];
}
