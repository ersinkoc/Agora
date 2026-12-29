import { createContext, useContext, useMemo, useState, type Dispatch, type ReactNode, type SetStateAction } from 'react';

interface Disclosure { expanded?: string; setExpanded: Dispatch<SetStateAction<string | undefined>>;
  folded: ReadonlySet<string>; setFolded: Dispatch<SetStateAction<ReadonlySet<string>>>;
  agentGroups: ReadonlySet<string>; setAgentGroups: Dispatch<SetStateAction<ReadonlySet<string>>> }
const MachineDisclosure = createContext<Disclosure | undefined>(undefined);

/** Window UI state: visits and width changes keep All rows, health groups and phone agent groups. Nothing is stored on disk. */
export function MachineDisclosureProvider({ children }: { children: ReactNode }) {
  const [expanded, setExpanded] = useState<string>();
  const [folded, setFolded] = useState<ReadonlySet<string>>(() => new Set(['offline']));
  const [agentGroups, setAgentGroups] = useState<ReadonlySet<string>>(() => new Set());
  const value = useMemo(() => ({ expanded, setExpanded, folded, setFolded, agentGroups, setAgentGroups }), [expanded, folded, agentGroups]);
  return <MachineDisclosure.Provider value={value}>{children}</MachineDisclosure.Provider>;
}

export function useMachineDisclosure(): Disclosure {
  const held = useContext(MachineDisclosure);
  // Standalone lists (including the component gallery) retain their ordinary local disclosure.
  const [expanded, setExpanded] = useState<string>();
  const [folded, setFolded] = useState<ReadonlySet<string>>(() => new Set(['offline']));
  const [agentGroups, setAgentGroups] = useState<ReadonlySet<string>>(() => new Set());
  return held ?? { expanded, setExpanded, folded, setFolded, agentGroups, setAgentGroups };
}
