import { createContext, useContext, useMemo, useState, type Dispatch, type ReactNode, type SetStateAction } from 'react';

interface Disclosure { expanded?: string; setExpanded: Dispatch<SetStateAction<string | undefined>>;
  folded: ReadonlySet<string>; setFolded: Dispatch<SetStateAction<ReadonlySet<string>>> }
const MachineDisclosure = createContext<Disclosure | undefined>(undefined);

/** Window UI state: a trip to a machine, another place or a narrower frame keeps the chosen All row. Nothing is stored on disk. */
export function MachineDisclosureProvider({ children }: { children: ReactNode }) {
  const [expanded, setExpanded] = useState<string>();
  const [folded, setFolded] = useState<ReadonlySet<string>>(() => new Set(['offline']));
  const value = useMemo(() => ({ expanded, setExpanded, folded, setFolded }), [expanded, folded]);
  return <MachineDisclosure.Provider value={value}>{children}</MachineDisclosure.Provider>;
}

export function useMachineDisclosure(): Disclosure {
  const held = useContext(MachineDisclosure);
  // Standalone lists (including the component gallery) retain their ordinary local disclosure.
  const [expanded, setExpanded] = useState<string>();
  const [folded, setFolded] = useState<ReadonlySet<string>>(() => new Set(['offline']));
  return held ?? { expanded, setExpanded, folded, setFolded };
}
