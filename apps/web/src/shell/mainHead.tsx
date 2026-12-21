import type { ReactNode } from 'react';

// A place's main-area head (t-4422, round 4 close audit item 8): its title, then one line of facts, as Home ("Home · 10 agents on 4
// machines"), Usage and Team chat start their main area. A window drawn as a canvas sets the facts on their own line under the title
// (ADR-0024 Amendment D decision 5; `shell.css`), a flat one beside it.
// `action`: the place's one action at the head's end (t-5295: Machines' "Add a machine").
// The head of a thing's detail too (ADR-0024 Amendment C, rule 2: one header, the name, its state and one primary action): `lead` is the
// avatar or icon before the name, `state` its state pill after it, and `facts` then go on their own line under the name.
export function MainHead({ title, facts, action, lead, state }: { title: string; facts?: string; action?: ReactNode; lead?: ReactNode; state?: ReactNode }) {
  if (!lead && !state) return <header className="shell-main-head"><h2 className="shell-main__title">{title}</h2>{facts && <span className="shell-meta">{facts}</span>}{action && <span className="shell-main-head__action">{action}</span>}</header>;
  return <header className="shell-main-head shell-main-head--detail">
    {lead && <span className="shell-main-head__lead">{lead}</span>}
    <div className="shell-main-head__name">
      <div className="shell-main-head__line"><h2 className="shell-main__title">{title}</h2>{state}</div>
      {facts && <span className="shell-meta">{facts}</span>}
    </div>
    {action && <span className="shell-main-head__action">{action}</span>}
  </header>;
}
