// A place's main-area head (t-4422, round 4 close audit item 8): its title, then one line of facts, as Home ("Home · 10 agents on 4
// machines"), Usage and Team chat start their main area.
export function MainHead({ title, facts }: { title: string; facts?: string }) {
  return <header className="shell-main-head"><h2 className="shell-main__title">{title}</h2>{facts && <span className="shell-meta">{facts}</span>}</header>;
}
