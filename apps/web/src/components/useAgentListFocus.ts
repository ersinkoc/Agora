import { useCallback, useLayoutEffect, useMemo, useRef, type FocusEvent } from 'react';

/** Focus stays local to the row; a regroup reads this ref without redrawing Explorer on every Tab. */
export function useAgentListFocus(fleet: readonly { id: string; parentId?: string }[]) {
  const parents = useMemo(() => new Map(fleet.map(a => [a.id, a.parentId])), [fleet]);
  const saved = useRef<{ id: string; place: string; container: HTMLElement; ancestors: string[]; portal: boolean; node: HTMLElement; path: number[]; part?: string; action?: string } | undefined>(undefined);
  const focus = (event: FocusEvent<HTMLElement>) => {
    const node = event.target as HTMLElement;
    const entry = node.closest<HTMLElement>('[data-agent-entry]');
    const back = node.closest<HTMLElement>('[data-agent-back]');
    const sheet = back?.closest<HTMLElement>('[data-agent-sheet]');
    const id = entry?.dataset.agentEntry ?? sheet?.dataset.agentSheet;
    if (!id) { saved.current = undefined; return; }
    const base = back ?? entry!;
    const path: number[] = [];
    let child: Element = node;
    while (child !== base && child.parentElement) { path.unshift([...child.parentElement.children].indexOf(child)); child = child.parentElement; }
    const marker = ['data-agent-row', 'data-agent-more', 'data-agent-rename', 'data-helper-toggle', 'data-agent-less'].find(key => node.hasAttribute(key));
    const part = marker ?? (node.hasAttribute('data-back-action') ? 'back-action' : back ? 'back' : node.closest('[data-agent-naming]') ? 'rename-input' : undefined);
    const ancestors: string[] = [];
    let parent = parents.get(id);
    while (parent && !ancestors.includes(parent)) { ancestors.push(parent); parent = parents.get(parent); }
    saved.current = { id, place: entry?.dataset.agentPlace ?? (back?.id.startsWith('agent-back-waiting-') ? 'waiting' : 'list'),
      container: event.currentTarget, ancestors, portal: !entry && !!sheet, node, path, part, action: node.getAttribute('title') ?? undefined };
  };
  const blur = (event: FocusEvent<HTMLElement>) => {
    const next = event.relatedTarget instanceof Element ? event.relatedTarget : undefined;
    const sameSheet = next?.closest<HTMLElement>('[data-agent-sheet]')?.dataset.agentSheet === saved.current?.id;
    if ((next && !event.currentTarget.contains(next) && !sameSheet) || (!event.relatedTarget && saved.current?.node.isConnected)) saved.current = undefined;
  };
  const restore = useCallback((): boolean => {
    const keep = saved.current;
    if (!keep || keep.node.isConnected || (document.activeElement && document.activeElement !== document.body)) return false;
    const entries = [...keep.container.querySelectorAll<HTMLElement>('[data-agent-entry]')].filter(e => e.dataset.agentEntry === keep.id);
    const entry = entries.find(e => e.dataset.agentPlace === keep.place) ?? entries[0];
    if (!entry) {
      const toggles = [...keep.container.querySelectorAll<HTMLButtonElement>('[data-helper-toggle]')];
      for (const id of keep.ancestors) { const toggle = toggles.find(t => t.dataset.helperToggle === id); if (toggle) { toggle.focus(); return true; } }
      return false;
    }
    const sheet = keep.portal ? [...document.querySelectorAll<HTMLElement>('[data-agent-sheet]')].find(e => e.dataset.agentSheet === keep.id) : undefined;
    const back = (sheet ?? entry).querySelector<HTMLElement>('[data-agent-back]');
    const inBack = keep.part === 'back' || keep.part === 'back-action' || keep.part === 'data-agent-less';
    if (inBack && !back) {
      if (entry.dataset.agentPlace === keep.place) return false; // Less/Escape return to More in the same copy.
      // The old frame's waiting copy went away as the agent resumed. Its ordinary row owns the focus now.
      const row = entry.querySelector<HTMLElement>('[data-agent-row]');
      if (!row) return false;
      row.focus();
      return document.activeElement === row;
    }
    const scope = keep.portal ? back! : entry;
    let target: Element | undefined = keep.part === 'back-action' ? [...back!.querySelectorAll<HTMLButtonElement>('[data-back-action]')].find(button => button.title === keep.action)
      : keep.part === 'back' ? back ?? undefined
      : keep.part === 'rename-input' ? entry.querySelector('[data-agent-naming] input') ?? undefined
      : keep.part ? scope.querySelector('[' + keep.part + ']') ?? undefined : entry;
    if (!keep.part || keep.part === 'back') for (const at of keep.path) target = target?.children[at];
    if (!(target instanceof HTMLElement)) target = inBack ? back?.querySelector('[data-agent-less]') ?? back ?? undefined : entry.querySelector('[data-agent-row]') ?? undefined;
    if (target instanceof HTMLButtonElement && target.disabled) target = back?.querySelector('[data-back-action]:not([disabled]), [data-agent-less]') ?? undefined;
    if (!(target instanceof HTMLElement)) return false;
    const field = keep.node instanceof HTMLInputElement && target instanceof HTMLInputElement ? keep.node : undefined;
    if (field && target instanceof HTMLInputElement) target.value = field.value;
    target.focus();
    if (field && target instanceof HTMLInputElement && field.selectionStart !== null) target.setSelectionRange(field.selectionStart, field.selectionEnd);
    return document.activeElement === target;
  }, []);
  useLayoutEffect(() => { restore(); });
  return { retained: () => saved.current?.id, restore, onFocusCapture: focus, onBlurCapture: blur };
}
